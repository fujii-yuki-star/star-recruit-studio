// @vitest-environment jsdom
// 音量の画面（MV-0022 決定5）＝音量の値の行・入りと終わりのフェード・音量をそろえる。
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
              markers: [
                { id: "MB", frame: 30, kind: "bar", label: "1" },
                { id: "MS", frame: 60, kind: "section" },
              ],
              layers: [
                {
                  ...(solid("FRONT") as Record<string, unknown>),
                  transform: {
                    ...(tf(0, 0) as Record<string, unknown>),
                    position: {
                      keyframes: [
                        { frame: 0, value: [100, 50], interpolation: "linear" },
                        {
                          frame: 30,
                          value: [300, 50],
                          interpolation: "linear",
                          spatialIn: [0, 40],
                        },
                      ],
                    },
                  },
                },
                {
                  ...(solid("BACK") as Record<string, unknown>),
                  type: "audio",
                  solid: undefined,
                  assetId: "ast_V",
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
      return { "/transform/position": [100, 50], "/audio/volumeDb": 0 };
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

const applied = (): unknown[] =>
  calls.filter((c) => c.cmd === "edit_apply").map((c) => c.args?.ops);

const selectBack = async (): Promise<void> => {
  const bar = screen.getByTestId("bar-BACK");
  bar.getBoundingClientRect = () => ({
    left: 0,
    top: 0,
    width: 100,
    height: 20,
    right: 100,
    bottom: 20,
    x: 0,
    y: 0,
    toJSON: () => ({}),
  });
  fireEvent.pointerDown(bar, { button: 0, clientX: 50 });
  fireEvent.pointerUp(screen.getByTestId("timeline"), { clientX: 50 });
  await waitFor(() => expect(screen.getByTestId("props-panel")).toBeTruthy());
};

describe("音量の画面（MV-0022 決定5）", () => {
  beforeEach(() => {
    calls.length = 0;
  });
  afterEach(cleanup);

  it("フェードとそろえる＝音のレイヤーを選んだときだけ・1 秒（fps で）", async () => {
    await mount();
    const names = ["入りのフェード", "終わりのフェード", "音量をそろえる"];
    const btns = names.map(
      (name) => screen.getByRole("button", { name }) as HTMLButtonElement,
    );
    expect(btns.map((b) => b.disabled)).toEqual([true, true, true]);
    await selectBack();
    await waitFor(() =>
      expect(btns.map((b) => b.disabled)).toEqual([false, false, false]),
    );
    for (const b of btns) {
      await act(async () => {
        fireEvent.click(b);
      });
    }
    expect(applied()).toEqual([
      [{ op: "fadeAudio", layerId: "BACK", inFrames: 30 }],
      [{ op: "fadeAudio", layerId: "BACK", outFrames: 30 }],
      [{ op: "normalizeLoudness", layerId: "BACK" }],
    ]);
  });

  it("値の欄に音量（dB）が出る・直すと音量を書く（音の欄が無ければ消音も）", async () => {
    await mount();
    await selectBack();
    const row = await screen.findByTestId("prop-/audio/volumeDb");
    expect(row.textContent).toContain("音量");
    expect(row.textContent).toContain("dB");
    const scrub = within(row).getByRole("spinbutton", { name: "音量" });
    await waitFor(() =>
      expect(scrub.getAttribute("aria-disabled")).toBe("false"),
    );
    expect(scrub.getAttribute("aria-valuenow")).toBe("0");
    // Enter で数を打つ欄へ
    fireEvent.keyDown(scrub, { key: "Enter" });
    const field = within(row).getByLabelText("音量");
    fireEvent.change(field, { target: { value: "-6" } });
    await act(async () => {
      fireEvent.keyDown(field, { key: "Enter" });
    });
    expect(applied().at(-1)).toEqual([
      {
        op: "updateLayer",
        layerId: "BACK",
        patch: { audio: { volumeDb: { value: -6 }, muted: false } },
      },
    ]);
  });
});
