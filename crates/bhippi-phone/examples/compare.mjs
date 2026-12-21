// Pictures of the rich demo chat on a phone, top to bottom, for putting next
// to the desktop's `chat-rich` smoke picture. `node look.mjs compare <demo.exe> <folder>`.
export async function compare({ js, shot, there, until, sleep, said, prefix = "phone-rich" }) {
  await js(`location.hash = "#/chat/${said.RICH}"`);
  await there(".transcript .rows .msg-user");
  await sleep(800);
  const height = await js(`chatView.box.scrollHeight`);
  const room = await js(`chatView.box.clientHeight`);
  let n = 0;
  for (let top = 0; ; top += Math.round(room * 0.85)) {
    await js(`chatView.stick = false; chatView.box.scrollTop = ${top}; 0`);
    await sleep(250);
    await shot(`${prefix}-${++n}`);
    if (top + room >= height || n >= 8) break;
  }
  console.log(`${n} pictures of a ${height} px chat`);
}
