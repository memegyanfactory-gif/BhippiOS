"""Copies vendor/gpui into the folder given and teaches it to
list what listens for the mouse (`Window::press_targets`). Debug use only."""
import os, shutil, sys

found = os.path.join(os.path.dirname(os.path.abspath(__file__)), "../../vendor/gpui")
shutil.copytree(found, sys.argv[1], dirs_exist_ok=True)
r = sys.argv[1] + '/src/'
p=r+'elements/div.rs'; s=open(p,encoding='utf8').read()
a='''                                Some(window.insert_hitbox(bounds, self.hitbox_behavior))
                            } else {
                                None
                            };
'''
assert s.count(a)==1
s=s.replace(a,a+'''                            if let Some(hitbox) = &hitbox {
                                let (clicks, presses) =
                                    (!self.click_listeners.is_empty(), !self.mouse_down_listeners.is_empty());
                                if clicks || presses {
                                    let mut name = global_id.map(|g| format!("{g:?}")).unwrap_or_default();
                                    #[cfg(any(feature = "inspector", debug_assertions))]
                                    if let Some(i) = _inspector_id {
                                        name = format!("{name} @{}", i.path.source_location);
                                    }
                                    window.note_press_target(hitbox.id, name, clicks, self.tooltip_builder.is_some());
                                }
                            }
''')
open(p,'w',encoding='utf8',newline='\n').write(s)
p=r+'window.rs'; s=open(p,encoding='utf8').read()
a='    pub fn dispatch_event(&mut self, event: PlatformInput, cx: &mut App) -> DispatchEventResult {'
i=s.index(a); i=s.rfind('\n\n',0,i)+1
s=s[:i]+'''
    pub(crate) fn note_press_target(&self, id: HitboxId, name: String, clicks: bool, tip: bool) {
        PRESS_TARGETS.with_borrow_mut(|m| m.insert((self.handle.window_id(), id), (name, clicks, tip)));
    }

    /// Everything on screen that listens for the mouse: where to press it,
    /// its name, whether it takes clicks, whether it has a tooltip.
    pub fn press_targets(&self) -> Vec<(Point<Pixels>, Bounds<Pixels>, String, bool, bool)> {
        let me = self.handle.window_id();
        let frame = &self.rendered_frame;
        let live: collections::FxHashSet<HitboxId> = frame.hitboxes.iter().map(|h| h.id).collect();
        PRESS_TARGETS.with_borrow_mut(|m| {
            m.retain(|(w, id), _| *w != me || live.contains(id));
            let view = Bounds { origin: Point::default(), size: self.viewport_size };
            let mut out = Vec::new();
            for h in &frame.hitboxes {
                let Some((name, clicks, tip)) = m.get(&(me, h.id)) else { continue };
                let b = h.bounds.intersect(&h.content_mask.bounds).intersect(&view);
                if b.size.width < px(3.) || b.size.height < px(3.) {
                    continue;
                }
                // Where nothing lies over it, and best where it is the one on top.
                let mut spot = None;
                for (fx, fy) in [(0.5, 0.5), (0.2, 0.5), (0.8, 0.5), (0.5, 0.15), (0.5, 0.85), (0.05, 0.1), (0.95, 0.1), (0.05, 0.9), (0.95, 0.9)] {
                    let at = point(b.origin.x + b.size.width * fx, b.origin.y + b.size.height * fy);
                    let hit = frame.hit_test(at);
                    let seen: Vec<_> = hit.ids.iter().take(hit.hover_hitbox_count).collect();
                    if !seen.contains(&&h.id) {
                        continue;
                    }
                    let top = seen.iter().find(|id| m.contains_key(&(me, ***id))) == Some(&&h.id);
                    if top {
                        spot = Some(at);
                        break;
                    }
                }
                if let Some(at) = spot {
                    out.push((at, b, name.clone(), *clicks, *tip));
                }
            }
            out
        })
    }
'''+s[i:]
s=s.replace('pub(crate) struct DispatchEventResult','#[allow(missing_docs)]\npub struct DispatchEventResult')
s=s.replace('/// An identifier for a [Hitbox] which also','thread_local! {\n    static PRESS_TARGETS: std::cell::RefCell<FxHashMap<(WindowId, HitboxId), (String, bool, bool)>> = Default::default();\n}\n\n/// An identifier for a [Hitbox] which also',1)
open(p,'w',encoding='utf8',newline='\n').write(s)
