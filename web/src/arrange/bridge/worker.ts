// Bridge worker: owns the WebSocket to the Togeda app's plug-in host (bridge/ in the repo), so audio and JSON
// never wait on the main thread. JSON commands pass through to the page; binary frames are the audio blocks of
// the page's own offline renders (client.render): their input goes out, their output comes back.

import { parseBridgeMessage, type BridgeMessage } from "./messages";

export type ToWorker =
  | { type: "connect"; url: string }
  | { type: "close" }
  | { type: "json"; msg: unknown }
  | { type: "render"; stream: number; on: boolean }     // a render chain's output goes to the page (client.render)
  | { type: "block"; data: ArrayBuffer };                // a render chain's input block, sent as is

export type FromWorker =
  | { type: "open"; url: string }
  | { type: "closed"; code: number }
  | { type: "json"; msg: BridgeMessage }
  | { type: "rendered"; data: ArrayBuffer };

let ws: WebSocket | null = null;
const renderStreams = new Set<number>();

const post = (m: FromWorker) => (self as unknown as Worker).postMessage(m);

// Bridge -> page: a render chain's processed block.
function receive(data: ArrayBuffer) {
  const dv = new DataView(data);
  if (dv.getUint8(0) !== 2) return;
  if (renderStreams.has(dv.getUint16(2, true))) (self as unknown as Worker).postMessage({ type: "rendered", data } satisfies FromWorker, [data]);
}

self.onmessage = (ev: MessageEvent<ToWorker>) => {
  const m = ev.data;
  switch (m.type) {
    case "connect": {
      if (ws) { ws.close(); renderStreams.clear(); } // the old bridge's stream ids mean nothing to the new one
      const s = new WebSocket(m.url);
      s.binaryType = "arraybuffer";
      s.onopen = () => post({ type: "open", url: m.url });
      s.onclose = (e) => { if (ws === s) { ws = null; renderStreams.clear(); post({ type: "closed", code: e.code }); } };
      s.onmessage = (e) => {
        if (typeof e.data !== "string") return receive(e.data);
        const msg = parseBridgeMessage(e.data);
        if (msg) post({ type: "json", msg });
      };
      ws = s;
      break;
    }
    case "close":
      ws?.close();
      break;
    case "json":
      if (ws?.readyState === WebSocket.OPEN) ws.send(JSON.stringify(m.msg));
      break;
    case "render":
      if (m.on) renderStreams.add(m.stream); else renderStreams.delete(m.stream);
      break;
    case "block":
      if (ws?.readyState === WebSocket.OPEN) ws.send(m.data);
      break;
  }
};
