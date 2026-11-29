import { describe, expect, it } from "vitest";
import { movePathKeyOp, moveTangentOp, pullTangentsOp } from "./motionPath";
import type { Keyframe, Layer } from "./types";

const layer = (keys: Keyframe[], extra: Partial<Layer> = {}): Layer => ({
  id: "A",
  name: "A",
  type: "solid",
  enabled: true,
  locked: false,
  inFrame: 0,
  outFrame: 100,
  startFrame: 0,
  transform: { position: { keyframes: keys } },
  ...extra,
});
const keysOf = (op: unknown): Keyframe[] =>
  (op as { patch: { transform: { position: { keyframes: Keyframe[] } } } }).patch.transform.position.keyframes;

const k0: Keyframe = { frame: 0, value: [10, 20, 5], interpolation: "linear" };
const k1: Keyframe = { frame: 30, value: [100, 20], interpolation: "linear", spatialIn: [0, 40] };

describe("道筋を掴んで直す（MV-0016 決定2）", () => {
  it("キーの位置＝そのキーだけ動く（3つ目の成分はそのまま・ほかのキーは変えない）", () => {
    const ks = keysOf(movePathKeyOp(layer([k0, k1]), 0, [5, -3]));
    expect(ks[0].value).toEqual([15, 17, 5]);
    expect(ks[1]).toEqual(k1);
  });

  it("取っ手＝その片方だけ動く（無ければ 0 から）", () => {
    const l = layer([k0, k1]);
    expect(keysOf(moveTangentOp(l, 30, "in", [1, 2]))[1]).toEqual({ ...k1, spatialIn: [1, 42] });
    const out = keysOf(moveTangentOp(l, 0, "out", [7, 0]))[0];
    expect(out.spatialOut).toEqual([7, 0]);
    expect(out.spatialIn).toBeUndefined();
  });

  it("Alt＋キー＝取っ手を引き出す（出＝掴んだ向き・入り＝逆）", () => {
    expect(keysOf(pullTangentsOp(layer([k0, k1]), 30, [6, -4]))[1]).toEqual({ ...k1, spatialOut: [6, -4], spatialIn: [-6, 4] });
  });

  it("錠・そのフレームのキーが無い・位置がキーフレームでない＝null", () => {
    expect(movePathKeyOp(layer([k0, k1], { locked: true }), 0, [1, 1])).toBeNull();
    expect(moveTangentOp(layer([k0, k1]), 7, "out", [1, 1])).toBeNull();
    expect(pullTangentsOp({ ...layer([]), transform: { position: { value: [0, 0] } } }, 0, [1, 1])).toBeNull();
  });
});
