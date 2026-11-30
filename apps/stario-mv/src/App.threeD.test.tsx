// @vitest-environment jsdom
// 2.5D の画面（MV-0018 ⑨-2）＝3D のスイッチ・カメラを足す・3D のレイヤーの値の欄（z と X/Y の回転）。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";

const handlers: Record<string, (p: unknown) => void> = {};
const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
const picked: string[] = [];

const comp = {
  id: "cmp_A",
  name: "本編",
  width: 640,
  height: 360,
  fps: { num: 30, den: 1 },
  durationFrames: 300,
};
const tf = (x: number, y: number): unknown => ({
  anchor: { value: [0, 0] },
  position: { value: [x, y] },
  scale: { value: [1, 1] },
  rotation: { value: 0 },
  opacity: { value: 1 },
});
const solid = (id: string, locked = false): unknown => ({
  id,
  name: `名前${id}`,
  type: "solid",
  enabled: true,
  locked,
  inFrame: 0,
  outFrame: 100,
  startFrame: 0,
  solid: { color: [1, 0, 0, 1], width: 10, height: 10 },
  transform: tf(100, 50),
});
const asset = {
  id: "ast_V",
  kind: "video",
  name: "海.mp4",
  sha256: "f".repeat(64),
  meta: { width: 640, height: 360, durationSec: 2 },
};

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (cmd === "initial_project") return "C:/v";
    if (cmd === "open_project")
      return {
        dir: "C:/v",
        name: "見本",
        mainCompositionId: "cmp_A",
        compositions: [comp],
        issues: [],
      };
    if (cmd === "edit_read")
      return {
        revision: "r1",
        project: {
          name: "見本",
          mainCompositionId: "cmp_A",
          assets: [asset],
          compositions: [
            {
              ...comp,
              markers: [],
              layers: [
                {
                  ...(solid("FRONT") as Record<string, unknown>),
                  transform: {
                    ...(tf(0, 0) as Record<string, unknown>),
                    position: { value: [100, 50, 200] },
                    rotationX: { value: 15 },
                    rotationY: { value: 0 },
                  },
                  threeD: true,
                },
                solid("BACK"),
                {
                  ...(solid("CAM") as Record<string, unknown>),
                  type: "camera",
                  solid: undefined,
                  camera: { zoom: { value: 888.9 } },
                  transform: {
                    ...(tf(320, 180) as Record<string, unknown>),
                    position: { value: [320, 180, -888.9] },
                  },
                },
              ],
            },
          ],
        },
      };
    if (cmd === "preset_list")
      return {
        presets: [
          {
            name: "フェードイン",
            description: "透明から",
            builtin: true,
            durationSec: 0.5,
            properties: [
              {
                path: "/transform/opacity",
                relative: false,
                kind: "keyframes",
              },
            ],
          },
          {
            name: "私の",
            description: null,
            builtin: false,
            durationSec: 1,
            properties: [
              {
                path: "/transform/position",
                relative: true,
                kind: "keyframes",
              },
            ],
          },
        ],
        broken: [{ file: "x.json", message: "壊れ" }],
      };
    if (cmd === "preset_save" || cmd === "preset_delete") return {};
    if (cmd === "edit_apply")
      return { applied: true, revision: "r2", reapplied: false, created: [] };
    if (cmd === "edit_eval")
      return {
        "/transform/position": [100, 50, 200],
        "/transform/rotationX": 15,
        "/transform/rotationY": 0,
        "/transform/rotation": 0,
      };
    if (cmd === "pick_asset_files") return picked;
    if (cmd === "preview_bounds")
      // 欄は jsdom では左上 (0,0)・画素比 1。窓の画素＝欄の画素。コンポジション 1 画素＝窓 0.5 画素。
      return {
        frame: 0,
        scale: 0.5,
        layers: [
          {
            layerId: "FRONT",
            corners: [
              [10, 10],
              [30, 10],
              [30, 30],
              [10, 30],
            ],
            // 親が 2 倍＝動かす量は親の座標で半分（MV-0010 決定5）
            parentLinear: [2, 0, 0, 2],
            path: {
              firstFrame: 0,
              points: [
                [50, 25],
                [100, 35],
                [150, 25],
              ],
              keys: [
                { frame: 0, at: [50, 25], out: null, in: null },
                { frame: 30, at: [150, 25], out: null, in: [150, 45] },
              ],
            },
          },
          {
            layerId: "BACK",
            corners: [
              [0, 0],
              [200, 0],
              [200, 200],
              [0, 200],
            ],
          },
        ],
      };
    return undefined;
  }),
}));
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async (name: string, f: (e: { payload: unknown }) => void) => {
    handlers[name] = (p) => f({ payload: p });
    return () => undefined;
  }),
}));

const { App } = await import("./App");

const applied = (): unknown[] =>
  calls.filter((c) => c.cmd === "edit_apply").map((c) => c.args?.ops);

async function mount(): Promise<HTMLElement> {
  render(<App />);
  await screen.findByTestId("bar-FRONT");
  const ov = screen.getByTestId("preview-overlay");
  await waitFor(() =>
    expect(calls.some((c) => c.cmd === "preview_bounds")).toBe(true),
  );
  // 枠の答えが届くのを待つ
  await act(async () => undefined);
  return ov;
}

async function selectFront(): Promise<void> {
  const ov = await mount();
  fireEvent.pointerDown(ov, { button: 0, clientX: 20, clientY: 20 });
  fireEvent.pointerUp(ov, { clientX: 20, clientY: 20 });
  await screen.findByTestId("prop-/transform/rotationX");
}

describe("2.5D の画面（MV-0018 ⑨-2）", () => {
  beforeEach(() => {
    calls.length = 0;
  });
  afterEach(cleanup);

  it("3D のスイッチ＝入っている行は押されている・押すと外す取引（z と X/Y の回転を捨てる）・入れる取引", async () => {
    await mount();
    const sw = within(screen.getByTestId("row-FRONT")).getByRole("button", {
      name: "3D",
    });
    expect(sw.getAttribute("aria-pressed")).toBe("true");
    expect(
      within(screen.getByTestId("row-BACK"))
        .getByRole("button", { name: "3D" })
        .getAttribute("aria-pressed"),
    ).toBe("false");
    // カメラはいつも空間にある＝スイッチは押せない
    expect(
      (
        within(screen.getByTestId("row-CAM")).getByRole("button", {
          name: "3D",
        }) as HTMLButtonElement
      ).disabled,
    ).toBe(true);
    await act(async () => {
      fireEvent.click(sw);
    });
    expect(applied()).toEqual([
      [
        {
          op: "updateLayer",
          layerId: "FRONT",
          patch: {
            threeD: null,
            transform: {
              rotationX: null,
              rotationY: null,
              position: { value: [100, 50] },
            },
          },
        },
      ],
    ]);
    await act(async () => {
      fireEvent.click(
        within(screen.getByTestId("row-BACK")).getByRole("button", {
          name: "3D",
        }),
      );
    });
    expect(applied()[1]).toEqual([
      {
        op: "updateLayer",
        layerId: "BACK",
        patch: {
          threeD: true,
          transform: {
            rotationX: { value: 0 },
            rotationY: { value: 0 },
            position: { value: [100, 50, 0] },
          },
        },
      },
    ]);
  });

  it("カメラを足す＝既定と同じ見え方のカメラをいちばん手前に", async () => {
    await mount();
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "カメラを足す" }));
    });
    const op = (applied()[0] as Record<string, unknown>[])[0] as {
      op: string;
      index: number;
      layer: { type: string; camera: unknown };
    };
    expect(op.op).toBe("addLayer");
    expect(op.index).toBe(0);
    expect(op.layer.type).toBe("camera");
    expect(op.layer.camera).toEqual({
      zoom: { value: 888.9 },
      pointOfInterest: { value: [320, 180, 0] },
    });
  });

  it("3D のレイヤーの値の欄＝位置に z・X/Y/Z の回転", async () => {
    await selectFront();
    expect(screen.getByLabelText("位置 z")).toBeTruthy();
    expect(screen.getByTestId("prop-/transform/rotationY")).toBeTruthy();
    expect(
      screen.getByTestId("prop-/transform/rotation").textContent,
    ).toContain("Z 回転");
  });
});
