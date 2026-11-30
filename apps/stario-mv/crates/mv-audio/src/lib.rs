//! すたりおMV の音の解析（γ0.3 の段階①・MV-0020）。
//!
//! - 解析は**純粋な計算**（[`features`]・[`beats`]）＝同じ音なら毎回同じ結果（プレビュー＝書き出し＝AI）。
//! - 外とつながるのは、FFmpeg で音を読み出す所（[`decode`]）と、キャッシュの読み書き（[`load_or_analyze`]）だけ。
//! - 時刻は**素材の秒**（レイヤーに置いた位置・速度は使う側で換算する）。

use rustfft::num_complex::Complex;
use rustfft::FftPlanner;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// 解析する音の速さ（1 チャンネル）。
pub const SAMPLE_RATE: u32 = 22050;
/// フーリエ変換の窓（数）。
pub const WINDOW: usize = 2048;
/// 窓のずらし（数）＝1 秒に約 43 回。
pub const HOP: usize = 512;
/// 波形の細かさ（1 秒の区切りの数＝10 ms）。
pub const WAVE_PER_SEC: u32 = 100;
/// 解析の版（方式を変えたら上げる＝古いキャッシュは使わない）。
pub const ANALYSIS_VERSION: u32 = 1;
/// つなぎで選ぶ 3 つの音域（Hz）＝低音・中音・高音（MV-0019 決定5）。
pub const BANDS3: [(f64, f64); 3] = [(20.0, 250.0), (250.0, 4000.0), (4000.0, 11025.0)];
/// 表示用の帯の数（対数の間隔・20〜11025 Hz）。
pub const DISPLAY_BANDS: usize = 24;
/// 大きさの dB を 0〜1 にする幅（-60 dB で 0・0 dB で 1）。
const FLOOR_DB: f64 = -60.0;
/// テンポを探す範囲（BPM）。
const BPM_MIN: f64 = 60.0;
const BPM_MAX: f64 = 200.0;
/// テンポの好み（ちょうど倍・半分の取り違えを減らす＝120 BPM 付近を少し好む）。
const BPM_PRIOR: f64 = 120.0;
/// 拍の並びの「間隔の守り方」の強さ（Ellis 2007 の tightness）。
const TIGHTNESS: f64 = 100.0;

/// 解析の結果（キャッシュに置く）。大きさは 0〜255（0〜1 を量子化＝ファイルを小さく）。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    pub version: u32,
    pub duration_sec: f64,
    /// スペクトラム・立ち上がりの 1 つ分の秒（HOP / SAMPLE_RATE）。
    pub hop_sec: f64,
    /// 1 つ目の時刻（窓の真ん中）。
    pub frame_offset_sec: f64,
    /// 10 ms ごとの最大値・RMS。
    pub wave_peak: Vec<u8>,
    pub wave_rms: Vec<u8>,
    /// ずらしごとの 3 つの音域の大きさ。
    pub bands3: Vec<[u8; 3]>,
    /// ずらしごとの表示用 24 帯。
    pub bands24: Vec<[u8; DISPLAY_BANDS]>,
    /// ずらしごとの音の立ち上がりの強さ（0 以上・標準偏差で割った値）。
    pub onset: Vec<f32>,
}

impl Features {
    /// ずらしの番号の時刻（秒）。
    pub fn frame_time(&self, i: usize) -> f64 {
        self.frame_offset_sec + i as f64 * self.hop_sec
    }
}

/// 0〜1 を 0〜255 に。
fn q(x: f64) -> u8 {
    (x.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// 0〜255 を 0〜1 に。
pub fn level(v: u8) -> f64 {
    f64::from(v) / 255.0
}

/// 大きさ（1＝最大）を dB で 0〜1 に（-60 dB 以下は 0）。
fn db01(amp: f64) -> f64 {
    if amp <= 0.0 {
        return 0.0;
    }
    ((20.0 * amp.log10() - FLOOR_DB) / -FLOOR_DB).clamp(0.0, 1.0)
}

/// 表示用の帯の境目（Hz・25 個＝24 帯）。
pub fn display_edges() -> [f64; DISPLAY_BANDS + 1] {
    let (lo, hi) = (20.0f64.ln(), (f64::from(SAMPLE_RATE) / 2.0).ln());
    let mut e = [0.0; DISPLAY_BANDS + 1];
    for (i, v) in e.iter_mut().enumerate() {
        *v = (lo + (hi - lo) * i as f64 / DISPLAY_BANDS as f64).exp();
    }
    e
}

/// 波形・スペクトラム・立ち上がりの強さを求める（`pcm`＝1 チャンネル・22050 Hz・-1〜1）。
pub fn features(pcm: &[f32]) -> Features {
    let sr = f64::from(SAMPLE_RATE);
    // 波形（10 ms ごと）
    let per = f64::from(SAMPLE_RATE) / f64::from(WAVE_PER_SEC);
    let n_wave = (pcm.len() as f64 / per).ceil() as usize;
    let (mut wave_peak, mut wave_rms) = (Vec::with_capacity(n_wave), Vec::with_capacity(n_wave));
    for i in 0..n_wave {
        let (a, b) = (
            (i as f64 * per) as usize,
            (((i + 1) as f64 * per) as usize).min(pcm.len()),
        );
        let s = &pcm[a..b.max(a)];
        let peak = s.iter().fold(0.0f64, |m, x| m.max(f64::from(x.abs())));
        let rms = if s.is_empty() {
            0.0
        } else {
            (s.iter().map(|x| f64::from(*x) * f64::from(*x)).sum::<f64>() / s.len() as f64).sqrt()
        };
        wave_peak.push(q(peak));
        wave_rms.push(q(rms));
    }
    // フーリエ変換（ハン窓・窓 2048・ずらし 512）。足りない最後は 0 で埋める
    let n_frames = if pcm.is_empty() {
        0
    } else {
        pcm.len().div_ceil(HOP)
    };
    let window: Vec<f64> = (0..WINDOW)
        .map(|i| 0.5 - 0.5 * (2.0 * std::f64::consts::PI * i as f64 / WINDOW as f64).cos())
        .collect();
    let fft = FftPlanner::<f64>::new().plan_fft_forward(WINDOW);
    let bin_hz = sr / WINDOW as f64;
    let edges = display_edges();
    let band_of = |lo: f64, hi: f64| {
        let a = ((lo / bin_hz).ceil() as usize).max(1);
        let b = ((hi / bin_hz).floor() as usize).min(WINDOW / 2);
        (a, b.max(a))
    };
    let b3: Vec<(usize, usize)> = BANDS3.iter().map(|(l, h)| band_of(*l, *h)).collect();
    let b24: Vec<(usize, usize)> = (0..DISPLAY_BANDS)
        .map(|i| band_of(edges[i], edges[i + 1]))
        .collect();
    // ハン窓の満幅の正弦は |X| ≒ 振幅 × 窓の長さ / 4
    let norm = 4.0 / WINDOW as f64;
    let mut bands3 = Vec::with_capacity(n_frames);
    let mut bands24 = Vec::with_capacity(n_frames);
    let mut flux = Vec::with_capacity(n_frames);
    let mut prev_log: Option<Vec<f64>> = None;
    let mut buf = vec![Complex::new(0.0, 0.0); WINDOW];
    for t in 0..n_frames {
        // 窓の真ん中が t × ずらし に来るように置く（前は 0）
        let start = (t * HOP) as isize - (WINDOW / 2) as isize;
        for (i, c) in buf.iter_mut().enumerate() {
            let k = start + i as isize;
            let x = if k >= 0 && (k as usize) < pcm.len() {
                f64::from(pcm[k as usize])
            } else {
                0.0
            };
            *c = Complex::new(x * window[i], 0.0);
        }
        fft.process(&mut buf);
        let mag: Vec<f64> = buf[..=WINDOW / 2].iter().map(|c| c.norm() * norm).collect();
        // 帯の大きさ＝帯の中のエネルギーの和の平方根（dB を 0〜1 に）
        let amp = |(a, b): (usize, usize)| mag[a..=b].iter().map(|m| m * m).sum::<f64>().sqrt();
        bands3.push([
            q(db01(amp(b3[0]))),
            q(db01(amp(b3[1]))),
            q(db01(amp(b3[2]))),
        ]);
        let mut row = [0u8; DISPLAY_BANDS];
        for (i, r) in row.iter_mut().enumerate() {
            *r = q(db01(amp(b24[i])));
        }
        bands24.push(row);
        // 立ち上がり＝対数の大きさの増えた分の和（スペクトルフラックス）
        let lg: Vec<f64> = mag.iter().map(|m| (1.0 + 100.0 * m).ln()).collect();
        let f = match &prev_log {
            Some(p) => lg.iter().zip(p).map(|(a, b)| (a - b).max(0.0)).sum(),
            None => 0.0,
        };
        flux.push(f);
        prev_log = Some(lg);
    }
    Features {
        version: ANALYSIS_VERSION,
        duration_sec: pcm.len() as f64 / sr,
        hop_sec: HOP as f64 / sr,
        frame_offset_sec: 0.0,
        wave_peak,
        wave_rms,
        bands3,
        bands24,
        onset: onset_envelope(&flux),
    }
}

/// 立ち上がりの強さ＝スペクトルフラックスを標準偏差で割る（音の大きさに左右されない）。
fn onset_envelope(flux: &[f64]) -> Vec<f32> {
    let n = flux.len().max(1) as f64;
    let m = flux.iter().sum::<f64>() / n;
    let sd = (flux.iter().map(|x| (x - m) * (x - m)).sum::<f64>() / n).sqrt();
    flux.iter()
        .map(|x| if sd > 1e-12 { (x / sd) as f32 } else { 0.0 })
        .collect()
}

/// 拍を求めるときに渡せるもの（MV-0020 決定3＝すべて任意）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BeatOptions {
    /// 拍子（1 小節の拍の数）。
    pub beats_per_bar: u32,
    /// テンポ（渡せば推定を飛ばす）。
    pub bpm: Option<f64>,
    /// 最初の拍（秒）。渡せばテンポの間隔の格子で置く。
    pub first_beat_sec: Option<f64>,
}

impl Default for BeatOptions {
    fn default() -> Self {
        Self {
            beats_per_bar: 4,
            bpm: None,
            first_beat_sec: None,
        }
    }
}

/// 拍とテンポ。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Beats {
    /// テンポ（音が無い・拍が取れない＝None）。
    pub bpm: Option<f64>,
    /// 拍（秒）。
    pub beats: Vec<f64>,
    /// 小節の頭（秒）＝拍の一部。
    pub downbeats: Vec<f64>,
}

/// 拍・テンポ・小節の頭（MV-0020 決定3）。
pub fn beats(f: &Features, opt: &BeatOptions) -> Beats {
    let o: Vec<f64> = f.onset.iter().map(|x| f64::from(*x)).collect();
    let bpm = opt.bpm.or_else(|| estimate_tempo(&o, f.hop_sec));
    let Some(bpm) = bpm.filter(|b| *b > 0.0) else {
        return Beats {
            bpm: None,
            beats: vec![],
            downbeats: vec![],
        };
    };
    let period = 60.0 / bpm;
    let beats: Vec<f64> = match opt.first_beat_sec {
        // 最初の拍とテンポの格子
        Some(first) => {
            let mut v = Vec::new();
            let mut t = first;
            while t <= f.duration_sec + 1e-9 {
                if t >= 0.0 {
                    v.push(t);
                }
                t += period;
            }
            v
        }
        None => track(&o, f.hop_sec, bpm)
            .into_iter()
            .map(|i| f.frame_time(i))
            .collect(),
    };
    // テンポは、並べた拍の時刻に引いた直線の傾きで細かくし直す（推定のテンポはずらしの細かさ〔約 23 ms〕で粗い）
    let bpm = match (opt.bpm, opt.first_beat_sec) {
        (None, None) => fitted_bpm(&beats).unwrap_or(bpm),
        _ => bpm,
    };
    let bpb = opt.beats_per_bar.max(1) as usize;
    let strength = |t: f64| {
        let i = ((t - f.frame_offset_sec) / f.hop_sec).round();
        if i < 0.0 {
            return 0.0;
        }
        o.get(i as usize).copied().unwrap_or(0.0)
    };
    // 小節の頭＝どの拍から数えると、頭の立ち上がりの和が最も大きいか
    let phase = (0..bpb)
        .max_by(|a, b| {
            let s = |p: usize| {
                beats
                    .iter()
                    .skip(p)
                    .step_by(bpb)
                    .map(|t| strength(*t))
                    .sum::<f64>()
            };
            s(*a)
                .partial_cmp(&s(*b))
                .unwrap_or(std::cmp::Ordering::Equal)
                .then(b.cmp(a))
        })
        .unwrap_or(0);
    let downbeats = beats.iter().skip(phase).step_by(bpb).copied().collect();
    Beats {
        bpm: Some(bpm),
        beats,
        downbeats,
    }
}

/// 区切りの候補を見る前後の小節の数（MV-0021 決定3）。
pub const SECTION_BARS: usize = 4;

/// 区切りの候補（素材の秒＝小節の頭）＝前後 4 小節の音の様子（表示用 24 帯と 3 音域の平均）の違いが目立って大きい所。
/// 候補どうしは 4 小節以上あける（MV-0021 決定3）。小節が足りなければ空。
pub fn sections(f: &Features, b: &Beats) -> Vec<f64> {
    let d = &b.downbeats;
    let k = SECTION_BARS;
    if d.len() < 2 * k + 1 {
        return vec![];
    }
    // 小節ごとの様子（その小節のずらしの平均）
    let bar_vec = |i: usize| {
        let (s, e) = (d[i], d.get(i + 1).copied().unwrap_or(f.duration_sec));
        let mut v = vec![0.0f64; DISPLAY_BANDS + 3];
        let mut n = 0.0;
        for (j, (row24, row3)) in f.bands24.iter().zip(&f.bands3).enumerate() {
            let t = f.frame_time(j);
            if t < s || t >= e {
                continue;
            }
            for (x, r) in v.iter_mut().zip(row24.iter().chain(row3.iter())) {
                *x += level(*r);
            }
            n += 1.0;
        }
        if n > 0.0 {
            v.iter_mut().for_each(|x| *x /= n);
        }
        v
    };
    let bars: Vec<Vec<f64>> = (0..d.len()).map(bar_vec).collect();
    let mean_of = |r: std::ops::Range<usize>| {
        let mut m = vec![0.0f64; DISPLAY_BANDS + 3];
        for i in r.clone() {
            for (a, x) in m.iter_mut().zip(&bars[i]) {
                *a += x / r.len() as f64;
            }
        }
        m
    };
    // 小節の頭 i での違い（前 4 小節と後 4 小節の平均の距離）
    let novelty: Vec<(usize, f64)> = (k..=d.len() - k)
        .map(|i| {
            let (p, q) = (mean_of(i - k..i), mean_of(i..i + k));
            (
                i,
                p.iter()
                    .zip(&q)
                    .map(|(a, b)| (a - b) * (a - b))
                    .sum::<f64>()
                    .sqrt(),
            )
        })
        .collect();
    let n = novelty.len() as f64;
    let mean = novelty.iter().map(|x| x.1).sum::<f64>() / n;
    let sd = (novelty
        .iter()
        .map(|x| (x.1 - mean) * (x.1 - mean))
        .sum::<f64>()
        / n)
        .sqrt();
    // 目立って大きい（平均 ＋ 標準偏差の半分より上）山を、大きい順に・4 小節以上あけて選ぶ
    let mut peaks: Vec<(usize, f64)> = novelty
        .iter()
        .enumerate()
        .filter(|(j, (_, v))| {
            let left = j.checked_sub(1).map_or(f64::MIN, |p| novelty[p].1);
            let right = novelty.get(j + 1).map_or(f64::MIN, |x| x.1);
            *v > mean + 0.5 * sd && *v >= left && *v > right
        })
        .map(|(_, x)| *x)
        .collect();
    peaks.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.0.cmp(&b.0))
    });
    let mut picked: Vec<usize> = Vec::new();
    for (i, _) in peaks {
        if picked.iter().all(|p| p.abs_diff(i) >= k) {
            picked.push(i);
        }
    }
    picked.sort_unstable();
    picked.into_iter().map(|i| d[i]).collect()
}

/// 拍の時刻に直線を引いた傾き（最小二乗）からのテンポ。拍が 4 つ未満なら None。
fn fitted_bpm(beats: &[f64]) -> Option<f64> {
    let n = beats.len();
    if n < 4 {
        return None;
    }
    let nf = n as f64;
    let mx = (nf - 1.0) / 2.0;
    let my = beats.iter().sum::<f64>() / nf;
    let (mut sxy, mut sxx) = (0.0, 0.0);
    for (i, y) in beats.iter().enumerate() {
        let dx = i as f64 - mx;
        sxy += dx * (y - my);
        sxx += dx * dx;
    }
    let slope = sxy / sxx;
    (slope > 0.0).then(|| 60.0 / slope)
}

/// 位置 `x`（小数）の値（線で補う）。
fn interp(o: &[f64], x: f64) -> f64 {
    if x < 0.0 {
        return 0.0;
    }
    let i = x.floor() as usize;
    let f = x - i as f64;
    match (o.get(i), o.get(i + 1)) {
        (Some(a), Some(b)) => a + (b - a) * f,
        (Some(a), None) => *a,
        _ => 0.0,
    }
}

/// テンポ（BPM）＝立ち上がりの強さの自己相関（1〜4 周期）× 120 BPM 付近の好み。音が無ければ None。
pub fn estimate_tempo(o: &[f64], hop_sec: f64) -> Option<f64> {
    if o.iter().all(|x| *x <= 0.0) {
        return None;
    }
    let score = |period: f64| {
        let bpm = 60.0 / (period * hop_sec);
        let prior = (-0.5 * ((bpm / BPM_PRIOR).log2() / 0.9).powi(2)).exp();
        let ac: f64 = (1..=4)
            .map(|m| {
                let lag = period * m as f64;
                let n = o.len() as f64 - lag;
                if n <= 1.0 {
                    return 0.0;
                }
                (0..o.len())
                    .map(|t| o[t] * interp(o, t as f64 + lag))
                    .sum::<f64>()
                    / n
            })
            .sum();
        ac * prior
    };
    let lag = |bpm: f64| 60.0 / (bpm * hop_sec);
    let (lo, hi) = (lag(BPM_MAX), lag(BPM_MIN));
    let best = |a: f64, b: f64, step: f64| {
        let mut x = a;
        let (mut bx, mut bs) = (a, f64::MIN);
        while x <= b {
            let s = score(x);
            if s > bs {
                (bx, bs) = (x, s);
            }
            x += step;
        }
        bx
    };
    // ずらし 0.25 ごとに探す（細かいテンポは並べた拍の直線で求め直す＝`fitted_bpm`）
    Some(60.0 / (best(lo, hi, 0.25) * hop_sec))
}

/// 拍の並び（ずらしの番号）＝立ち上がりが強い所とテンポの間隔の両方に合う並び（動的計画法・Ellis 2007）。
pub fn track(o: &[f64], hop_sec: f64, bpm: f64) -> Vec<usize> {
    let n = o.len();
    if n == 0 {
        return vec![];
    }
    let p = 60.0 / (bpm * hop_sec);
    let mut score = vec![0.0f64; n];
    let mut prev = vec![usize::MAX; n];
    for t in 0..n {
        let (a, b) = (
            (t as f64 - 2.0 * p).round().max(0.0) as isize,
            (t as f64 - p / 2.0).round() as isize,
        );
        let mut best = (0.0f64, usize::MAX);
        let mut found = false;
        for tau in a..=b {
            if tau < 0 || tau as usize >= t {
                continue;
            }
            let d = (t - tau as usize) as f64 / p;
            let s = score[tau as usize] - TIGHTNESS * d.ln().powi(2);
            if !found || s > best.0 {
                best = (s, tau as usize);
                found = true;
            }
        }
        // つないで得にならない（前の並びの点が 0 以下）なら、ここから新しく並べる＝曲の頭の前の弱い所に最初の拍が付かない
        if found && best.0 > 0.0 {
            score[t] = o[t] + best.0;
            prev[t] = best.1;
        } else {
            score[t] = o[t];
        }
    }
    // 終わりの 1 周期の中でいちばん高い所から戻る
    let tail = ((n as f64 - p).max(0.0)) as usize;
    let mut t = (tail..n)
        .max_by(|a, b| {
            score[*a]
                .partial_cmp(&score[*b])
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .unwrap_or(n - 1);
    let mut out = vec![t];
    while prev[t] != usize::MAX {
        t = prev[t];
        out.push(t);
    }
    out.reverse();
    out
}

/// 素材の音を 1 チャンネル・22050 Hz の数に読み出す（映像は音だけ）。音が無ければ失敗。
pub fn decode(ffmpeg: &Path, media: &Path) -> Result<Vec<f32>, String> {
    let out = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(media)
        .args(["-vn", "-ac", "1", "-ar"])
        .arg(SAMPLE_RATE.to_string())
        .args(["-f", "f32le", "-"])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("FFmpeg を起動できませんでした（{e}）。"))?;
    if !out.status.success() {
        return Err(format!(
            "音を読み出せませんでした（{}）。音の入った素材か確かめてください。",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let pcm: Vec<f32> = out
        .stdout
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect();
    if pcm.is_empty() {
        return Err("音が入っていません（音の無い素材です）。".into());
    }
    Ok(pcm)
}

/// キャッシュの場所（`cache/analysis/<指紋>-v<版>.json`）。
pub fn cache_path(project_dir: &Path, sha256: &str) -> PathBuf {
    project_dir
        .join("cache")
        .join("analysis")
        .join(format!("{sha256}-v{ANALYSIS_VERSION}.json"))
}

/// キャッシュがあれば読み、無ければ解析して置く（指紋が無ければ置かない＝MV-0020 決定4）。2 つ目＝キャッシュから読んだか。
pub fn load_or_analyze(
    ffmpeg: &Path,
    project_dir: &Path,
    media: &Path,
    sha256: Option<&str>,
) -> Result<(Features, bool), String> {
    let path = sha256.map(|s| cache_path(project_dir, s));
    if let Some(p) = &path {
        if let Ok(s) = std::fs::read_to_string(p) {
            if let Ok(f) = serde_json::from_str::<Features>(&s) {
                if f.version == ANALYSIS_VERSION {
                    return Ok((f, true));
                }
            }
        }
    }
    let f = features(&decode(ffmpeg, media)?);
    if let Some(p) = &path {
        // 置けなくても解析の結果は使える（次に作り直すだけ）。途中のファイルを残さない
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = p.with_extension("json.writing");
        if let Ok(s) = serde_json::to_string(&f) {
            if std::fs::write(&tmp, s).is_ok() && std::fs::rename(&tmp, p).is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }
    Ok((f, false))
}
