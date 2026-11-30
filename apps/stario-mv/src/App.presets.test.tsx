// @vitest-environment jsdom
// 動きのプリセットの欄（MV-0017 ⑧-2）＝一覧・当てる（ボタン・ダブルクリック・タイムラインとプレビューへ運ぶ）・保存・消す。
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
                solid("BACK"),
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

const ofCmd = (cmd: string): (Record<string, unknown> | undefined)[] =>
  calls.filter((c) => c.cmd === cmd).map((c) => c.args);

async function selectFront(): Promise<HTMLElement> {
  const ov = await mount();
  fireEvent.pointerDown(ov, { button: 0, clientX: 20, clientY: 20 });
  fireEvent.pointerUp(ov, { clientX: 20, clientY: 20 });
  await screen.findByTestId("motion-path");
  return ov;
}

const preset = (name: string): HTMLElement =>
  screen.getByTestId(`preset-${name}`);

describe("動きのプリセットの欄（MV-0017 ⑧-2）", () => {
  beforeEach(() => {
    calls.length = 0;
  });
  afterEach(cleanup);

  it("一覧＝同梱と自分のもの・自分のものだけ消せる・読めないファイルを知らせる・言葉で絞る", async () => {
    await mount();
    await screen.findByTestId("preset-フェードイン");
    expect(within(preset("フェードイン")).getByText("同梱")).toBeTruthy();
    expect(
      within(preset("フェードイン")).queryByRole("button", { name: "消す" }),
    ).toBeNull();
    expect(
      within(preset("私の")).getByRole("button", { name: "消す" }),
    ).toBeTruthy();
    expect(screen.getByRole("alert").textContent).toContain("x.json（壊れ）");
    fireEvent.change(screen.getByLabelText("プリセットを探す"), {
      target: { value: "透明" },
    });
    expect(screen.queryByTestId("preset-私の")).toBeNull();
    expect(screen.getByTestId("preset-フェードイン")).toBeTruthy();
  });

  it("当てる＝選んだレイヤーに今の時刻から（選ぶまで押せない）・ダブルクリックでも", async () => {
    await mount();
    const btn = await waitFor(() =>
      within(preset("フェードイン")).getByRole("button", { name: "当てる" }),
    );
    expect((btn as HTMLButtonElement).disabled).toBe(true);
    fireEvent.doubleClick(preset("フェードイン"));
    expect(applied()).toEqual([]);
    cleanup();
    calls.length = 0;
    await selectFront();
    act(() =>
      handlers["preview-status"]({
        compositionId: "cmp_A",
        frame: 12,
        playing: false,
        fps: 0,
        dropped: 0,
      }),
    );
    await act(async () => {
      fireEvent.click(
        within(preset("フェードイン")).getByRole("button", { name: "当てる" }),
      );
    });
    expect(applied()).toEqual([
      [
        {
          op: "applyPreset",
          layerIds: ["FRONT"],
          preset: "フェードイン",
          atFrame: 12,
        },
      ],
    ]);
    await act(async () => {
      fireEvent.doubleClick(preset("私の"));
    });
    expect(applied()[1]).toEqual([
      { op: "applyPreset", layerIds: ["FRONT"], preset: "私の", atFrame: 12 },
    ]);
  });

  it("運んで当てる＝タイムラインの行・プレビューのレイヤー（選んでいなくても）・何も無い所なら当てない", async () => {
    const ov = await mount();
    await screen.findByTestId("preset-私の");
    fireEvent.pointerDown(preset("私の"), { button: 0 });
    await act(async () => {
      fireEvent.pointerUp(screen.getByTestId("row-BACK"));
    });
    expect(applied()).toEqual([
      [{ op: "applyPreset", layerIds: ["BACK"], preset: "私の", atFrame: 0 }],
    ]);
    fireEvent.pointerDown(preset("フェードイン"), { button: 0 });
    await act(async () => {
      fireEvent.pointerUp(ov, { clientX: 20, clientY: 20 });
    });
    expect(applied()[1]).toEqual([
      {
        op: "applyPreset",
        layerIds: ["FRONT"],
        preset: "フェードイン",
        atFrame: 0,
      },
    ]);
    // 運ぶのをやめたあとに行で離しても当てない
    await act(async () => {
      fireEvent.pointerUp(screen.getByTestId("row-BACK"));
    });
    // 何も無い所に落とす
    fireEvent.pointerDown(preset("フェードイン"), { button: 0 });
    await act(async () => {
      fireEvent.pointerUp(document.body);
    });
    expect(applied()).toHaveLength(2);
    // 開いた値の行に落としても、そのレイヤー
    fireEvent.click(
      screen.getByRole("button", { name: "名前FRONTの値を開く" }),
    );
    fireEvent.pointerDown(preset("フェードイン"), { button: 0 });
    await act(async () => {
      fireEvent.pointerUp(
        screen.getByTestId("prop-row-FRONT-/transform/position"),
      );
    });
    expect(applied()[2]).toEqual([
      {
        op: "applyPreset",
        layerIds: ["FRONT"],
        preset: "フェードイン",
        atFrame: 0,
      },
    ]);
  });

  it("保存＝選んだレイヤーの動いている値を今の時刻を基準に・同じ名前は上書き・同梱の名前は押せない・選んでいなければ知らせる", async () => {
    await mount();
    await screen.findByTestId("preset-私の");
    fireEvent.click(screen.getByRole("button", { name: "保存…" }));
    fireEvent.change(screen.getByLabelText("プリセットの名前"), {
      target: { value: "新しい" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存" }));
    expect(ofCmd("preset_save")).toEqual([]);
    expect(screen.getByText(/レイヤーを1つ選んで/)).toBeTruthy();
    cleanup();
    calls.length = 0;
    await selectFront();
    act(() =>
      handlers["preview-status"]({
        compositionId: "cmp_A",
        frame: 20,
        playing: false,
        fps: 0,
        dropped: 0,
      }),
    );
    fireEvent.click(screen.getByRole("button", { name: "保存…" }));
    fireEvent.change(screen.getByLabelText("プリセットの名前"), {
      target: { value: "フェードイン" },
    });
    expect(
      (screen.getByRole("button", { name: "保存" }) as HTMLButtonElement)
        .disabled,
    ).toBe(true);
    fireEvent.change(screen.getByLabelText("プリセットの名前"), {
      target: { value: " 私の " },
    });
    await act(async () => {
      fireEvent.click(screen.getByRole("button", { name: "上書き" }));
    });
    expect(ofCmd("preset_save")).toEqual([
      {
        dir: "C:/v",
        layerId: "FRONT",
        properties: ["/transform/position"],
        name: "私の",
        referenceFrame: 20,
        overwrite: true,
      },
    ]);
    await waitFor(() =>
      expect(screen.getByText("「私の」を保存しました。")).toBeTruthy(),
    );
    expect(ofCmd("preset_list").length).toBe(2);
    fireEvent.click(screen.getByRole("button", { name: "保存…" }));
    fireEvent.change(screen.getByLabelText("プリセットの名前"), {
      target: { value: "別" },
    });
    await act(async () => {
      fireEvent.keyDown(screen.getByLabelText("プリセットの名前"), {
        key: "Enter",
      });
    });
    expect(ofCmd("preset_save")[1]).toMatchObject({
      name: "別",
      overwrite: false,
    });
  });

  it("消す＝自分のものをごみ箱へ・一覧を読み直す", async () => {
    await mount();
    await screen.findByTestId("preset-私の");
    await act(async () => {
      fireEvent.click(
        within(preset("私の")).getByRole("button", { name: "消す" }),
      );
    });
    expect(ofCmd("preset_delete")).toEqual([{ name: "私の" }]);
    await waitFor(() =>
      expect(screen.getByText("「私の」をごみ箱へ移しました。")).toBeTruthy(),
    );
    expect(ofCmd("preset_list").length).toBe(2);
  });
});
