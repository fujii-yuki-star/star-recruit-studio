// @vitest-environment jsdom
// 動きの道筋と取っ手（MV-0016 ⑦）＝選んだレイヤーの道筋・キーと取っ手を掴む・Alt で取っ手を引き出す。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

const handlers: Record<string, (p: unknown) => void> = {};
const calls: { cmd: string; args?: Record<string, unknown> }[] = [];
const picked: string[] = [];

const comp = { id: "cmp_A", name: "本編", width: 640, height: 360, fps: { num: 30, den: 1 }, durationFrames: 300 };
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
const asset = { id: "ast_V", kind: "video", name: "海.mp4", sha256: "f".repeat(64), meta: { width: 640, height: 360, durationSec: 2 } };

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
    calls.push({ cmd, args });
    if (cmd === "initial_project") return "C:/v";
    if (cmd === "open_project")
      return { dir: "C:/v", name: "見本", mainCompositionId: "cmp_A", compositions: [comp], issues: [] };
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
                        { frame: 30, value: [300, 50], interpolation: "linear", spatialIn: [0, 40] },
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
    if (cmd === "edit_apply") return { applied: true, revision: "r2", reapplied: false, created: [] };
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
            corners: [[10, 10], [30, 10], [30, 30], [10, 30]],
            // 親が 2 倍＝動かす量は親の座標で半分（MV-0010 決定5）
            parentLinear: [2, 0, 0, 2],
            path: {
              firstFrame: 0,
              points: [[50, 25], [100, 35], [150, 25]],
              keys: [
                { frame: 0, at: [50, 25], out: null, in: null },
                { frame: 30, at: [150, 25], out: null, in: [150, 45] },
              ],
            },
          },
          { layerId: "BACK", corners: [[0, 0], [200, 0], [200, 200], [0, 200]] },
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

const applied = (): unknown[] => calls.filter((c) => c.cmd === "edit_apply").map((c) => c.args?.ops);

async function mount(): Promise<HTMLElement> {
  render(<App />);
  await screen.findByTestId("bar-FRONT");
  const ov = screen.getByTestId("preview-overlay");
  await waitFor(() => expect(calls.some((c) => c.cmd === "preview_bounds")).toBe(true));
  // 枠の答えが届くのを待つ
  await act(async () => undefined);
  return ov;
}

const posKeys = (ops: unknown): Record<string, unknown>[] =>
  (ops as { patch: { transform: { position: { keyframes: Record<string, unknown>[] } } } }[])[0].patch.transform.position.keyframes;

async function selectFront(): Promise<HTMLElement> {
  const ov = await mount();
  fireEvent.pointerDown(ov, { button: 0, clientX: 20, clientY: 20 });
  fireEvent.pointerUp(ov, { clientX: 20, clientY: 20 });
  await screen.findByTestId("motion-path");
  return ov;
}

/** 道筋のもの（キー・取っ手）を掴んで (dx, dy)（欄の画素）だけ動かして離す。 */
async function dragPath(el: Element, ov: HTMLElement, dx: number, dy: number, alt = false): Promise<void> {
  const r = { x: Number(el.getAttribute("x") ?? el.getAttribute("cx")), y: Number(el.getAttribute("y") ?? el.getAttribute("cy")) };
  fireEvent.pointerDown(el, { button: 0, clientX: r.x, clientY: r.y, altKey: alt });
  fireEvent.pointerMove(ov, { clientX: r.x + dx, clientY: r.y + dy });
  await act(async () => {
    fireEvent.pointerUp(ov, { clientX: r.x + dx, clientY: r.y + dy });
  });
}

describe("動きの道筋と取っ手（MV-0016 ⑦）", () => {
  beforeEach(() => {
    calls.length = 0;
  });
  afterEach(cleanup);

  it("選んだレイヤーの道筋（点・キー・長さのある取っ手だけ）を描く・道筋の無いレイヤーは描かない", async () => {
    const ov = await selectFront();
    const mp = screen.getByTestId("motion-path");
    expect(mp.querySelectorAll(".mp-dot")).toHaveLength(3);
    expect(screen.getByTestId("path-key-0")).toBeTruthy();
    expect(screen.getByTestId("path-key-30")).toBeTruthy();
    expect(screen.getByTestId("path-in-30").getAttribute("cy")).toBe("45");
    expect(screen.queryByTestId("path-out-30")).toBeNull();
    expect(screen.queryByTestId("path-out-0")).toBeNull();
    fireEvent.pointerDown(ov, { button: 0, clientX: 100, clientY: 100 });
    fireEvent.pointerUp(ov, { clientX: 100, clientY: 100 });
    expect(screen.queryByTestId("motion-path")).toBeNull();
  });

  it("キーを掴む＝そのキーの位置（欄の画素÷倍率 0.5÷親の 2 倍）・枠は動かさない", async () => {
    const ov = await selectFront();
    const box = screen.getByTestId("selection-box").querySelector("polygon")?.getAttribute("points");
    const key = screen.getByTestId("path-key-30");
    const r = { x: Number(key.getAttribute("x")), y: Number(key.getAttribute("y")) };
    fireEvent.pointerDown(key, { button: 0, clientX: r.x, clientY: r.y });
    fireEvent.pointerMove(ov, { clientX: r.x + 10, clientY: r.y });
    expect(screen.getByTestId("selection-box").querySelector("polygon")?.getAttribute("points")).toBe(box);
    expect(Number(screen.getByTestId("path-key-30").getAttribute("x"))).toBe(r.x + 10);
    await act(async () => {
      fireEvent.pointerUp(ov, { clientX: r.x + 10, clientY: r.y });
    });
    const ks = posKeys(applied()[0]);
    expect(ks[1].value).toEqual([310, 50]);
    expect(ks[0].value).toEqual([100, 50]);
  });

  it("取っ手を掴む＝その取っ手だけ", async () => {
    const ov = await selectFront();
    await dragPath(screen.getByTestId("path-in-30"), ov, 0, 5);
    expect(posKeys(applied()[0])[1].spatialIn).toEqual([0, 45]);
  });

  it("Alt＋キー＝取っ手を引き出す（出＝掴んだ向き・入り＝逆）", async () => {
    const ov = await selectFront();
    await dragPath(screen.getByTestId("path-key-0"), ov, 5, 0, true);
    const k = posKeys(applied()[0])[0];
    expect(k.spatialOut).toEqual([5, 0]);
    expect(k.spatialIn).toEqual([-5, 0]);
    expect(k.value).toEqual([100, 50]);
  });

  it("動かさずに離したら何も送らない", async () => {
    const ov = await selectFront();
    await dragPath(screen.getByTestId("path-key-0"), ov, 0, 0);
    expect(applied()).toEqual([]);
  });
});
