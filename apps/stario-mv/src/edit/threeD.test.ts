// 2.5D の画面（MV-0018 ⑨-2）の純粋な関数＝値の欄の行・3D のスイッチ・カメラを足す。
import { describe, expect, it } from "vitest";
import { DEFAULT_ZOOM_RATIO, addCameraOp, toggle3dOp } from "./layerOps";
import { clampFor, propDefsFor } from "./props";
import type { Composition, Layer } from "./types";

const base = (extra: Partial<Layer> = {}): Layer => ({
  id: "L",
  name: "赤",
  type: "solid",
  enabled: true,
  locked: false,
  inFrame: 0,
  outFrame: 30,
  startFrame: 0,
  transform: {
    anchor: { value: [0, 0] },
    position: { value: [10, 20] },
    scale: { value: [1, 1] },
    rotation: { value: 0 },
    opacity: { value: 1 },
  },
  ...extra,
});

const comp = {
  id: "C",
  width: 640,
  height: 360,
  layers: [],
} as unknown as Composition;

describe("2.5D の画面（MV-0018 ⑨-2）", () => {
  it("値の欄＝2D は今のまま・3D は位置が3成分で X/Y/Z の回転・カメラは位置・目標点・回転・ズームだけ", () => {
    const flat = propDefsFor(base());
    expect(flat.map((d) => d.label)).toEqual([
      "アンカー",
      "位置",
      "大きさ",
      "回転",
      "不透明度",
    ]);
    expect(flat.find((d) => d.path === "/transform/position")?.dims).toBe(2);
    const deep = propDefsFor(base({ threeD: true }));
    expect(deep.map((d) => d.label)).toEqual([
      "アンカー",
      "位置",
      "大きさ",
      "X 回転",
      "Y 回転",
      "Z 回転",
      "不透明度",
    ]);
    expect(deep.find((d) => d.path === "/transform/position")?.dims).toBe(3);
    const cam = propDefsFor(base({ type: "camera" }));
    expect(cam.map((d) => [d.path, d.dims])).toEqual([
      ["/transform/position", 3],
      ["/camera/pointOfInterest", 3],
      ["/transform/rotationX", 1],
      ["/transform/rotationY", 1],
      ["/transform/rotation", 1],
      ["/camera/zoom", 1],
    ]);
    // 3D の図形も図形の行を足す
    const shape = propDefsFor(
      base({ type: "shape", threeD: true, shape: { kind: "ellipse" } }),
    );
    expect(shape.at(-1)?.path).toBe("/shape/size");
    expect(shape.find((d) => d.path === "/transform/position")?.dims).toBe(3);
    // ズームは 1 より小さくしない
    expect(clampFor("/camera/zoom", [-5])).toEqual([1]);
  });

  it("3D のスイッチを入れる＝位置に z（0）を足し X/Y の回転を出す・外す＝捨てる", () => {
    expect(toggle3dOp(base())).toEqual({
      op: "updateLayer",
      layerId: "L",
      patch: {
        threeD: true,
        transform: {
          rotationX: { value: 0 },
          rotationY: { value: 0 },
          position: { value: [10, 20, 0] },
        },
      },
    });
    const keyed = base({
      threeD: true,
      transform: {
        ...base().transform,
        position: {
          keyframes: [
            {
              frame: 0,
              value: [1, 2, 3],
              interpolation: "linear",
              spatialOut: [4, 5, 6],
            },
            {
              frame: 9,
              value: [7, 8, 9],
              interpolation: "linear",
              spatialIn: [1, 1],
            },
          ],
        },
      },
    });
    expect(toggle3dOp(keyed)).toEqual({
      op: "updateLayer",
      layerId: "L",
      patch: {
        threeD: null,
        transform: {
          rotationX: null,
          rotationY: null,
          position: {
            keyframes: [
              {
                frame: 0,
                value: [1, 2],
                interpolation: "linear",
                spatialOut: [4, 5],
              },
              {
                frame: 9,
                value: [7, 8],
                interpolation: "linear",
                spatialIn: [1, 1],
              },
            ],
          },
        },
      },
    });
    // キーフレームの取っ手も入れるときは 3 成分に
    const on = toggle3dOp(
      base({
        transform: {
          ...base().transform,
          position: {
            keyframes: [
              {
                frame: 0,
                value: [1, 2],
                interpolation: "linear",
                spatialIn: [3, 4],
              },
            ],
          },
        },
      }),
    );
    expect(
      (on as unknown as { patch: { transform: { position: unknown } } }).patch
        .transform.position,
    ).toEqual({
      keyframes: [
        {
          frame: 0,
          value: [1, 2, 0],
          interpolation: "linear",
          spatialIn: [3, 4, 0],
        },
      ],
    });
    // 位置が式なら位置は書かない
    const expr = toggle3dOp(
      base({
        transform: {
          ...base().transform,
          position: { expression: { language: "js", source: "x" } },
        },
      }),
    );
    expect(
      (expr as unknown as { patch: { transform: Record<string, unknown> } })
        .patch.transform.position,
    ).toBeUndefined();
  });

  it("カメラを足す＝既定のカメラと同じ見え方（真ん中を正面から・幅 × 1.3889）・いちばん手前", () => {
    const zoom = Math.round(640 * DEFAULT_ZOOM_RATIO * 10) / 10;
    expect(zoom).toBe(888.9);
    expect(addCameraOp(comp)).toEqual({
      op: "addLayer",
      compositionId: "C",
      index: 0,
      layer: {
        name: "カメラ",
        type: "camera",
        camera: {
          zoom: { value: zoom },
          pointOfInterest: { value: [320, 180, 0] },
        },
        transform: {
          anchor: { value: [0, 0] },
          position: { value: [320, 180, -zoom] },
          scale: { value: [1, 1] },
          rotation: { value: 0 },
          opacity: { value: 1 },
          rotationX: { value: 0 },
          rotationY: { value: 0 },
        },
      },
    });
  });

  it("既定のカメラの比は Rust と同じ値", async () => {
    const { readFileSync } = await import("node:fs");
    const rust = readFileSync(
      new URL("../../crates/mv-core/src/eval.rs", import.meta.url),
      "utf8",
    );
    const m = /pub const DEFAULT_ZOOM_RATIO: f64 = ([0-9.]+);/.exec(rust);
    expect(Number(m?.[1])).toBe(DEFAULT_ZOOM_RATIO);
  });
});
