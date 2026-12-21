// Voxel42 protocol 11. Integer coordinates stay BigInt through the WASM
// boundary. Only offsets within a block and view angles are floating point.
const VERSION = 11;
export const DAY_SECONDS = 20 * 60;

export function encodeHello(radius, coords = null) {
  const view = new DataView(new ArrayBuffer(coords ? 19 : 3));
  view.setUint8(0, 1);
  view.setUint8(1, VERSION);
  view.setUint8(2, radius);
  if (coords) {
    view.setBigInt64(3, coords[0], true);
    view.setBigInt64(11, coords[1], true);
  }
  return view.buffer;
}

function action(tag, length, pose, radius) {
  const view = new DataView(new ArrayBuffer(length));
  view.setUint8(0, tag);
  view.setUint8(1, radius);
  for (let i = 0; i < 3; i++) {
    view.setBigInt64(2 + 8*i, pose.block[i], true);
    view.setFloat32(26 + 4*i, pose.feet[i], true);
  }
  view.setFloat32(38, pose.yaw, true);
  return view;
}

export function encodeMove(pose, radius) {
  return action(2, 42, pose, radius).buffer;
}

export function encodeEdit(pose, radius, cell, value) {
  const view = action(3, 74, pose, radius);
  view.setFloat32(42, pose.pitch, true);
  for (let i = 0; i < 3; i++) view.setBigInt64(46 + 8*i, cell[i], true);
  view.setUint32(70, value, true);
  return view.buffer;
}

// Decode a whole frame before applying any of it. DataView rejects truncated
// fields, including a partial final record. Accept Node buffers for the tests.
export function decodeFrame(bytes) {
  const view = ArrayBuffer.isView(bytes)
    ? new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength)
    : new DataView(bytes);
  let p = 0;
  const u8 = () => view.getUint8(p++);
  const i8 = () => view.getInt8(p++);
  const u16 = () => { const n = view.getUint16(p, true); p += 2; return n; };
  const u32 = () => { const n = view.getUint32(p, true); p += 4; return n; };
  const i64 = () => { const n = view.getBigInt64(p, true); p += 8; return n; };
  const f32 = () => { const n = view.getFloat32(p, true); p += 4; return n; };
  const cell = () => [i64(), i64(), i64(), u32()];
  const clock = () => {
    const seconds = u32() / 1000;
    if (seconds >= DAY_SECONDS) throw new RangeError("Invalid server clock");
    return seconds;
  };
  const tag = u8();
  let frame;
  if (tag === 0x11 && u8() === VERSION) {
    frame = { type: "welcome", id: u32(), seed: u32(), side: Boolean(u8()), count: u16(), clock: clock() };
  } else if (tag === 0x12) {
    frame = { type: "batch", count: u16() };
  } else {
    throw new Error("The client and server versions differ. Reload after updating both.");
  }
  const records = [];
  while (p < view.byteLength) {
    const kind = u8();
    switch (kind) {
      case 1:
      case 2: {
        const id = u32();
        const block = kind === 1 ? [i64(), i64(), i64()] : [i8(), i8(), i8()];
        records.push({ type: kind === 1 ? "player" : "delta", id, block, feet: [f32(), f32(), f32()], yaw: f32() });
        break;
      }
      case 3: records.push({ type: "leave", id: u32() }); break;
      case 4:
      case 7: records.push({ type: "snapshot", cell: cell(), grain: kind === 7 ? u32() : 0 }); break;
      case 5:
      case 8: records.push({ type: "edit", id: u32(), cell: cell(), grain: kind === 8 ? u32() : 0 }); break;
      case 6: {
        const length = u16();
        const end = p + length;
        if (end > view.byteLength) throw new Error("Truncated server message");
        const message = new TextDecoder().decode(new Uint8Array(view.buffer, view.byteOffset + p, length));
        records.push({ type: "error", message });
        p = end;
        break;
      }
      case 9: records.push({ type: "harvest", id: u16() }); break;
      case 10: records.push({ type: "clock", clock: clock() }); break;
      default: throw new Error("Unknown server record");
    }
  }
  frame.records = records;
  return frame;
}
