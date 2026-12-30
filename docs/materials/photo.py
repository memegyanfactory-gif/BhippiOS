"""Photographs for surfaces that sums alone do not draw well enough: bark, moss, forest floor, rock.

    python docs/materials/photo.py photo  oak_bark 1 2 3      one seamless picture for every number
    python docs/materials/photo.py maps   oak_bark 2          the picture chosen becomes its maps

It talks to a ComfyUI that runs on this PC (127.0.0.1:8188), one job at a time. The picture is made by
MiniMax H3 Image or, with "with": "flux", by FLUX.2 klein 4B; its maps by Comfy Tatami on
Qwen-Image-Edit-2509. FLUX.2 klein 4B, Tatami and Qwen-Image-Edit-2509 are under Apache 2.0. MiniMax H3
has a community licence that leaves out some countries, also for its pictures; every picture made with it
is marked ("made_with"), so that it can be made again with another model. What is wanted stands in
photos.json. Work lies in D:/BhippiBuild/photos (or BHIPPI_PHOTOS); what is finished is packed by
picture.py.
"""
import io, json, os, sys, time, urllib.error, urllib.parse, urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
AT = os.environ.get('COMFY', 'http://127.0.0.1:8188')
WORK = Path(os.environ.get('BHIPPI_PHOTOS', 'D:/BhippiBuild/photos'))
LIST = HERE / 'photos.json'


def call(path, body=None):
    q = urllib.request.Request(AT + path, None if body is None else json.dumps(body).encode(), {'Content-Type': 'application/json'})
    try:
        return urllib.request.urlopen(q, timeout=60).read()
    except urllib.error.HTTPError as e:
        raise SystemExit(f'ComfyUI says no: {e.read().decode(errors="replace")[:1500]}')


def run(nodes, longest=900):
    """Runs one job and gives back the files it wrote: {node: [bytes]}."""
    t = time.time()
    job = json.loads(call('/prompt', {'prompt': nodes, 'client_id': 'materials'}))['prompt_id']
    while True:
        time.sleep(1.0)
        h = json.loads(call('/history/' + job)).get(job)
        if h:
            break
        if time.time() - t > longest:
            call('/queue', {'delete': [job]})
            raise SystemExit('This job takes too long.')
    s = h.get('status', {})
    if s.get('status_str') != 'success':
        for m in s.get('messages', []):
            if m[0] == 'execution_error':
                raise SystemExit(f"{m[1].get('node_type')}: {m[1].get('exception_message')}")
        raise SystemExit('The job failed.')
    out = {}
    for node, o in h['outputs'].items():
        for p in o.get('images', []):
            out.setdefault(node, []).append(call('/view?' + urllib.parse.urlencode({'filename': p['filename'], 'subfolder': p.get('subfolder', ''), 'type': p.get('type', 'output')})))
    return out, time.time() - t


def photo_job(text, seed, size):
    return {
        '1': {'class_type': 'UNETLoader', 'inputs': {'unet_name': 'flux-2-klein-4b-fp8.safetensors', 'weight_dtype': 'default'}},
        '2': {'class_type': 'CLIPLoader', 'inputs': {'clip_name': 'qwen_3_4b.safetensors', 'type': 'flux2', 'device': 'default'}},
        '3': {'class_type': 'VAELoader', 'inputs': {'vae_name': 'flux2-vae.safetensors'}},
        '4': {'class_type': 'SeamlessTiling', 'inputs': {'model': ['1', 0], 'tile_x': True, 'tile_y': True}},
        '5': {'class_type': 'SeamlessTilingVAE', 'inputs': {'vae': ['3', 0], 'tile_x': True, 'tile_y': True}},
        '6': {'class_type': 'CLIPTextEncode', 'inputs': {'clip': ['2', 0], 'text': text}},
        '7': {'class_type': 'ConditioningZeroOut', 'inputs': {'conditioning': ['6', 0]}},
        '8': {'class_type': 'CFGGuider', 'inputs': {'model': ['4', 0], 'positive': ['6', 0], 'negative': ['7', 0], 'cfg': 1}},
        '9': {'class_type': 'KSamplerSelect', 'inputs': {'sampler_name': 'euler'}},
        '10': {'class_type': 'Flux2Scheduler', 'inputs': {'steps': 4, 'width': size, 'height': size}},
        '11': {'class_type': 'EmptyFlux2LatentImage', 'inputs': {'width': size, 'height': size, 'batch_size': 1}},
        '12': {'class_type': 'RandomNoise', 'inputs': {'noise_seed': seed}},
        '13': {'class_type': 'SamplerCustomAdvanced', 'inputs': {'noise': ['12', 0], 'guider': ['8', 0], 'sampler': ['9', 0], 'sigmas': ['10', 0], 'latent_image': ['11', 0]}},
        '14': {'class_type': 'VAEDecode', 'inputs': {'samples': ['13', 0], 'vae': ['5', 0]}},
        '15': {'class_type': 'PreviewImage', 'inputs': {'images': ['14', 0]}},
    }


def minimax_job(text, seed, size):
    """As Comfy's own workflow makes the picture (image_tatami_t2mat), with the smaller reader of words."""
    return {
        '1': {'class_type': 'UNETLoader', 'inputs': {'unet_name': 'minimax_h3_image_pruned_int8_convrot.safetensors', 'weight_dtype': 'default'}},
        '2': {'class_type': 'CLIPLoader', 'inputs': {'clip_name': 'qwen3vl_32b_minimax_h3_nvfp4_awq.safetensors', 'type': 'minimax', 'device': 'default'}},
        '3': {'class_type': 'VAELoader', 'inputs': {'vae_name': 'minimax_h3_image_vae_fp16.safetensors'}},
        '4': {'class_type': 'SeamlessTiling', 'inputs': {'model': ['1', 0], 'tile_x': True, 'tile_y': True}},
        '5': {'class_type': 'SeamlessTilingVAE', 'inputs': {'vae': ['3', 0], 'tile_x': True, 'tile_y': True}},
        '6': {'class_type': 'MiniMaxH3ImageConditioning', 'inputs': {'clip': ['2', 0], 'prompt': text, 'width': size, 'height': size}},
        '7': {'class_type': 'ConditioningZeroOut', 'inputs': {'conditioning': ['6', 0]}},
        '13': {'class_type': 'KSampler', 'inputs': {'model': ['4', 0], 'positive': ['6', 0], 'negative': ['7', 0], 'latent_image': ['6', 1], 'seed': seed, 'steps': 6, 'cfg': 1, 'sampler_name': 'euler', 'scheduler': 'simple', 'denoise': 1}},
        '14': {'class_type': 'VAEDecode', 'inputs': {'samples': ['13', 0], 'vae': ['5', 0]}},
        '15': {'class_type': 'PreviewImage', 'inputs': {'images': ['14', 0]}},
    }


def maps_job(picture, only=('color', 'normal', 'height', 'rough', 'ao')):
    """The five maps, as Comfy's own workflow makes them (image_tatami_i2mat); or some of them."""
    n = {
        'model': {'class_type': 'UNETLoader', 'inputs': {'unet_name': 'qwen_image_edit_2509_int8_convrot.safetensors', 'weight_dtype': 'default'}},
        'tiled': {'class_type': 'SeamlessTiling', 'inputs': {'model': ['model', 0], 'tile_x': True, 'tile_y': True}},
        'flow': {'class_type': 'ModelSamplingAuraFlow', 'inputs': {'model': ['tiled', 0], 'shift': 1.73, 'sampling': 'img_to_img_velocity'}},
        'noise': {'class_type': 'DisableNoise', 'inputs': {}},
        'sampler': {'class_type': 'KSamplerSelect', 'inputs': {'sampler_name': 'euler'}},
        'sigmas': {'class_type': 'ManualSigmas', 'inputs': {'sigmas': '0.5, 0'}},
        'photo': {'class_type': 'LoadImage', 'inputs': {'image': picture}},
    }
    vae = {'color': 'marigold_v2_albedo_vae', 'rough': 'marigold_v2_albedo_vae', 'height': 'marigold_v2_depth_log_stage2_vae', 'ao': 'marigold_v2_depth_log_stage2_vae', 'normal': 'marigold_v2_normals_vae'}
    told = {'color': 'albedo', 'rough': 'albedo', 'height': 'depth', 'ao': 'depth', 'normal': 'normals'}
    lora = {'color': 'basecolor', 'rough': 'roughness', 'height': 'height', 'ao': 'ao', 'normal': 'normal'}
    for v in sorted({vae[m] for m in only}):
        n['v_' + v] = {'class_type': 'VAELoader', 'inputs': {'vae_name': v + '.safetensors'}}
        n['t_' + v] = {'class_type': 'SeamlessTilingVAE', 'inputs': {'vae': ['v_' + v, 0], 'tile_x': True, 'tile_y': True}}
        n['e_' + v] = {'class_type': 'VAEEncode', 'inputs': {'pixels': ['photo', 0], 'vae': ['t_' + v, 0]}}
    for c in sorted({told[m] for m in only}):
        n['c_' + c] = {'class_type': 'ConditioningLoader', 'inputs': {'conditioning_name': f'marigold_v2_{c}_conditioning.safetensors'}}
    for m in only:
        n['l_' + m] = {'class_type': 'LoraLoaderModelOnly', 'inputs': {'model': ['flow', 0], 'lora_name': f'comfy_tatami_{lora[m]}.safetensors', 'strength_model': 1}}
        n['g_' + m] = {'class_type': 'BasicGuider', 'inputs': {'model': ['l_' + m, 0], 'conditioning': ['c_' + told[m], 0]}}
        n['s_' + m] = {'class_type': 'SamplerCustomAdvanced', 'inputs': {'noise': ['noise', 0], 'guider': ['g_' + m, 0], 'sampler': ['sampler', 0], 'sigmas': ['sigmas', 0], 'latent_image': ['e_' + vae[m], 0]}}
        n['d_' + m] = {'class_type': 'VAEDecode', 'inputs': {'samples': ['s_' + m, 0], 'vae': ['t_' + vae[m], 0]}}
        end = ['d_' + m, 0]
        if m in ('color', 'height', 'normal'):
            n['p_' + m] = {'class_type': 'MarigoldV2PostProcess', 'inputs': {'image': end, 'prediction': {'color': 'albedo', 'height': 'depth', 'normal': 'normals'}[m]}}
            end = ['p_' + m, 0]
        n['o_' + m] = {'class_type': 'SaveImageAdvanced', 'inputs': {'images': end, 'filename_prefix': f'materials_work/{m}', 'format': 'png', 'format.bit_depth': '16-bit' if m == 'height' else '8-bit', 'format.input_color_space': 'sRGB', 'format.channels': 'auto' if m in ('color', 'normal') else 'grayscale (1 channel)'}}
    return n


def upload(path, name):
    edge = 'materials'
    body = b''.join([f'--{edge}\r\nContent-Disposition: form-data; name="image"; filename="{name}"\r\nContent-Type: image/png\r\n\r\n'.encode(), path.read_bytes(), f'\r\n--{edge}\r\nContent-Disposition: form-data; name="overwrite"\r\n\r\ntrue\r\n--{edge}--\r\n'.encode()])
    q = urllib.request.Request(AT + '/upload/image', body, {'Content-Type': 'multipart/form-data; boundary=' + edge})
    return json.loads(urllib.request.urlopen(q, timeout=60).read())['name']


def main():
    from PIL import Image
    what, name, *more = [*sys.argv[1:], ''] if len(sys.argv) == 2 else sys.argv[1:]
    want = json.loads(LIST.read_text(encoding='utf-8'))
    q = want['photos'].get(name, {})
    WORK.mkdir(parents=True, exist_ok=True)
    if what == 'photo':
        for seed in [int(x) for x in more] or [1]:
            text = want['before'] + q['text'] + want['after']
            made = q.get('with', 'minimax')
            out, took = run((minimax_job if made == 'minimax' else photo_job)(text, seed, q.get('px', 2048)), 1800)
            p = WORK / f'{name}-{seed}.png'
            p.write_bytes(out['15'][0])
            p.with_suffix('.txt').write_text(json.dumps({'made_with': made, 'seed': seed, 'text': text}, indent=1), encoding='utf-8')
            print(p, Image.open(p).size, f'{took:.0f} s', flush=True)
    elif what == 'free':
        call('/free', {'unload_models': True, 'free_memory': True})
    elif what == 'maps':
        # Many at once: one kind of map after the other, so that the big model is changed only five times.
        all_, up = [], {}
        for one in [name, *more]:
            n, _, seed = one.partition(':')
            q = want['photos'].get(n, {})
            tmp = WORK / '_up.png'
            Image.open(WORK / f"{n}-{seed or q.get('pick', 1)}.png").convert('RGB').resize((q.get('maps_px', 2048),) * 2, Image.LANCZOS).save(tmp)
            up[n] = upload(tmp, f'materials_work_{n}.png')
            all_.append(n)
        for m in os.environ.get('MAPS', 'normal height color rough').split():
            for n in all_:
                out, took = run(maps_job(up[n], (m,)))
                (WORK / f'{n}.{m}.png').write_bytes(out['o_' + m][0])
                print(n, m, f'{took:.0f} s', Image.open(WORK / f'{n}.{m}.png').mode, flush=True)

if __name__ == '__main__':
    main()
