// @vitest-environment jsdom
// マーカー（MV-0021 γ0.3 ②）＝描く・掴んで動かす・Ctrl で消す・ダブルクリックで直す・* と「マーカーを打つ」・拍をマーカーに。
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
    if (cmd === "edit_eval") return { "/transform/position": [100, 50] };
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

describe("マーカー（MV-0021 決定2）", () => {
  beforeEach(() => {
    calls.length = 0;
  });
  afterEach(cleanup);

  it("種類ごとに描く・掴んで動かす（離すと1つの取引）・動かさなければ何もしない", async () => {
    await mount();
    const bar = screen.getByTestId("marker-MB");
    expect(bar.className).toContain("kind-bar");
    expect(screen.getByTestId("marker-MS").className).toContain("kind-section");
    expect(bar.getAttribute("aria-label")).toContain("小節のマーカー「1」");
    fireEvent.pointerDown(bar, { button: 0, clientX: 100 });
    fireEvent.pointerUp(bar, { clientX: 100 });
    expect(applied()).toEqual([]);
    // jsdom の 1 フレーム＝1 画素。30 → 56 へ＝区切りのマーカー（60）に吸着する
    fireEvent.pointerDown(bar, { button: 0, clientX: 100 });
    fireEvent.pointerMove(bar, { clientX: 126 });
    await act(async () => {
      fireEvent.pointerUp(bar, { clientX: 126 });
    });
    expect(applied()).toEqual([
      [{ op: "updateMarker", markerId: "MB", patch: { frame: 60 } }],
    ]);
    // 吸着を外せば（S）そのまま 56
    fireEvent.keyDown(window, { key: "s" });
    fireEvent.pointerDown(bar, { button: 0, clientX: 100 });
    fireEvent.pointerMove(bar, { clientX: 126 });
    await act(async () => {
      fireEvent.pointerUp(bar, { clientX: 126 });
    });
    expect(applied()[1]).toEqual([
      { op: "updateMarker", markerId: "MB", patch: { frame: 56 } },
    ]);
  });

  it("Ctrl を押しながら押す＝消す・ダブルクリック＝名前と種類を直す", async () => {
    await mount();
    await act(async () => {
      fireEvent.pointerDown(screen.getByTestId("marker-MS"), {
        button: 0,
        ctrlKey: true,
      });
    });
    expect(applied()).toEqual([[{ op: "removeMarkers", markerIds: ["MS"] }]]);
    fireEvent.doubleClick(screen.getByTestId("marker-MB"));
    const ed = screen.getByTestId("marker-editor");
    fireEvent.change(within(ed).getByLabelText("マーカーの名前"), {
      target: { value: "サビ" },
    });
    fireEvent.change(within(ed).getByLabelText("マーカーの種類"), {
      target: { value: "section" },
    });
    await act(async () => {
      fireEvent.click(within(ed).getByRole("button", { name: "決める" }));
    });
    expect(applied()[1]).toEqual([
      {
        op: "updateMarker",
        markerId: "MB",
        patch: { label: "サビ", kind: "section" },
      },
    ]);
    expect(screen.queryByTestId("marker-editor")).toBeNull();
    // Esc でやめる＝何も送らない
    fireEvent.doubleClick(screen.getByTestId("marker-MB"));
    fireEvent.keyDown(screen.getByLabelText("マーカーの名前"), {
      key: "Escape",
    });
    expect(screen.queryByTestId("marker-editor")).toBeNull();
    expect(applied()).toHaveLength(2);
  });

  it("* と「マーカーを打つ」＝今の時刻に自由のマーカー", async () => {
    await mount();
    act(() =>
      handlers["preview-status"]({
        compositionId: "cmp_A",
        frame: 7,
        playing: false,
        fps: 0,
        dropped: 0,
      }),
    );
    await act(async () => {
      fireEvent.keyDown(window, { key: "*" });
    });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "マーカーを打つ" }));
    });
    expect(applied()).toEqual([
      [{ op: "addMarker", compositionId: "cmp_A", frame: 7, kind: "free" }],
      [{ op: "addMarker", compositionId: "cmp_A", frame: 7, kind: "free" }],
    ]);
  });

  it("拍をマーカーに＝音のレイヤーを選んだときだけ", async () => {
    await mount();
    const btn = screen.getByRole("button", {
      name: "拍をマーカーに",
    }) as HTMLButtonElement;
    expect(btn.disabled).toBe(true);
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
    await waitFor(() => expect(btn.disabled).toBe(false));
    await act(async () => {
      fireEvent.click(btn);
    });
    expect(applied()).toEqual([[{ op: "beatsToMarkers", layerId: "BACK" }]]);
  });
});

it("キーを掴んで動かすとマーカー（拍の格子）に吸着する", async () => {
  calls.length = 0;
  await mount();
  fireEvent.click(screen.getByRole("button", { name: "名前FRONTの値を開く" }));
  const key = screen.getByTestId("kf-FRONT-/transform/position-30");
  fireEvent.pointerDown(key, { button: 0, clientX: 30 });
  fireEvent.pointerMove(screen.getByTestId("timeline"), { clientX: 57 });
  await act(async () => {
    fireEvent.pointerUp(screen.getByTestId("timeline"), { clientX: 57 });
  });
  const ops = applied()[0] as {
    patch: { transform: { position: { keyframes: { frame: number }[] } } };
  }[];
  expect(ops[0].patch.transform.position.keyframes.map((k) => k.frame)).toEqual(
    [0, 60],
  );
  cleanup();
});
