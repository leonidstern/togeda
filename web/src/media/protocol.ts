// Messages between the main thread (index.ts) and the media worker.

/** What the media worker knows about one source, by hash. */
export interface Meta {
  hash: string;
  name: string;
  size: number;
  format: string;
  rate: number;
  channels: number;
  frames: number;
  bits: number;
  float: boolean;
  /** WAV bext time reference in source frames, or -1 (ENG-55). */
  bwf: number;
  /** Device rates with a complete decoded copy in cache/. */
  decoded: number[];
  /** Device rates with a decoded Opus proxy in cache/. */
  proxies: number[];
}

export type Calibration = {
  status: "ok" | "no-signal" | "unreliable";
  latencyFrames: number;
  spreadMs: number;
};

export type PcmResult = { channels: Float32Array[]; quality: "original" | "proxy" };

export type Request =
  /** `check`: the blob came from the server, so its bytes are hashed and must be `hash` (security review 2026-11-09). */
  | { id: number; op: "import"; blob: Blob; name: string; rate: number; hash?: string; check?: boolean }
  /** A file's SHA-256 (hex), to check a download that isn't imported (a picture, Save to Computer). */
  | { id: number; op: "hash"; blob: Blob }
  | { id: number; op: "take"; pcm: Float32Array; rate: number; channels: number; name: string }
  /** A warped clip: `map` is flat (output frame, source frame) pairs at `rate`; stored and imported like a take. */
  | { id: number; op: "warp"; blob: Blob; rate: number; map: number[]; name: string }
  | { id: number; op: "pcm"; hash: string; rate: number; start: number; frames: number }
  | { id: number; op: "peaks"; hash: string }
  | { id: number; op: "storePeaks"; hash: string; bytes: Uint8Array }
  | { id: number; op: "storeProxy"; hash: string; bytes: Uint8Array; rate: number; meta: Partial<Meta> }
  | { id: number; op: "meta"; hash: string }
  | { id: number; op: "original"; hash: string }
  | { id: number; op: "calSignal"; rate: number }
  | { id: number; op: "calibrate"; rec: Float32Array; rate: number };

/** A Request without its id (the pipeline adds it). */
type DistributiveOmit<T, K extends PropertyKey> = T extends unknown ? Omit<T, K> : never;
export type RequestBody = DistributiveOmit<Request, "id">;

export type Reply =
  | { id: number; progress: { phase: "hash" | "decode"; done: number } }
  | { id: number; error: string }
  | {
      id: number;
      result:
        | { meta: Meta; persistent: boolean }
        | PcmResult
        | Uint8Array
        | Float32Array
        | Calibration
        | Meta
        | Blob
        | boolean
        | string
        | null;
    };
