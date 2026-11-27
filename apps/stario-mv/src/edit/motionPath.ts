// 動きの道筋と取っ手（MV-0016）の純粋な関数＝キーの位置・取っ手を動かす取引。
// ⚠️ 道筋の点は Rust が描画の核で求める（`preview_bounds` の `layers[].path`）。ここは**動かす量から取引を組み立てるだけ**。
// ⚠️ 位置と取っ手は親の座標で書く＝動かす量は呼ぶ側で親の向きと大きさの逆を通してから渡す（`toParentDelta`）。
import { animAt, nestPatch } from "./props";
import type { Keyframe, Layer, Op } from "./types";
import type { Point } from "./overlay";

/** 道筋のキー1つ（窓の画素）。取っ手は長さが 0 でないときだけ。 */
export interface PathKeyPx {
  frame: number;
  at: Point;
  out: Point | null;
  in: Point | null;
}

/** 道筋（窓の画素）＝最初のキーのフレームからの点。 */
export interface PathPx {
  firstFrame: number;
  points: Point[];
  keys: PathKeyPx[];
}

export type TangentSide = "out" | "in";

const FIELD: Record<TangentSide, "spatialOut" | "spatialIn"> = { out: "spatialOut", in: "spatialIn" };

function rewrite(l: Layer, frame: number, change: (k: Keyframe) => Keyframe): Op | null {
  const keys = animAt(l, "/transform/position")?.keyframes;
  if (l.locked || !keys || !keys.some((k) => k.frame === frame)) return null;
  const keyframes = keys.map((k) => (k.frame === frame ? change(k) : k));
  return { op: "updateLayer", layerId: l.id, patch: nestPatch("/transform/position", { keyframes }) };
}

function vec(v: unknown): number[] {
  return Array.isArray(v) ? (v as number[]) : [Number(v) || 0, 0];
}

/** そのキーの位置を `d`（親の座標の差）だけ動かす（3つ目の成分はそのまま）。錠・キーが無ければ null。 */
export function movePathKeyOp(l: Layer, frame: number, d: Point): Op | null {
  return rewrite(l, frame, (k) => {
    const v = vec(k.value);
    return { ...k, value: [v[0] + d[0], v[1] + d[1], ...v.slice(2)] };
  });
}

/** そのキーの取っ手（出＝spatialOut・入り＝spatialIn）を `d` だけ動かす。もう片方は変えない。 */
export function moveTangentOp(l: Layer, frame: number, side: TangentSide, d: Point): Op | null {
  return rewrite(l, frame, (k) => {
    const t = vec(k[FIELD[side]] ?? [0, 0]);
    return { ...k, [FIELD[side]]: [t[0] + d[0], t[1] + d[1], ...t.slice(2)] };
  });
}

/** `Alt`＋キーを掴む＝取っ手を引き出す（出＝`d`・入り＝その逆＝なめらかな曲がり）。 */
export function pullTangentsOp(l: Layer, frame: number, d: Point): Op | null {
  return rewrite(l, frame, (k) => ({ ...k, spatialOut: [d[0], d[1]], spatialIn: [0 - d[0], 0 - d[1]] })); // ⚠️ -d だと 0 が -0 になる（JSON に -0 を書かない）
}
