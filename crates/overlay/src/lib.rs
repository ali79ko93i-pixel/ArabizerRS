//! `arabizer-overlay` — Live OCR & offline English-to-Arabic translation overlay
//! pipeline for Windows games.
//!
//! Coordinates screen capture, PaddleOCR v5/v6 ONNX inference, offline
//! Bergamot/MarianMT translation, pure-Rust frame/text deduplication caching,
//! and topmost click-through overlay rendering.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use serde::{Deserialize, Serialize};

/// Virtual key / hotkey binding for controlling the overlay at runtime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hotkey {
    F8,
    F9,
    F10,
    F11,
    F12,
    Custom(u32),
}

/// Hotkey bindings for overlay visibility and capture control.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyConfig {
    /// Toggles overlay window visibility (default: `F8`).
    pub toggle_overlay: Hotkey,
    /// Pauses or resumes live screen capture & OCR (default: `F9`).
    pub toggle_capture: Hotkey,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            toggle_overlay: Hotkey::F8,
            toggle_capture: Hotkey::F9,
        }
    }
}

/// Screen-space capture rectangle in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CaptureRegion {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl CaptureRegion {
    pub fn validate(&self) -> Result<()> {
        ensure!(self.width > 0, "capture region width must be > 0");
        ensure!(self.height > 0, "capture region height must be > 0");
        Ok(())
    }
}

/// Configuration for the live OCR translation overlay pipeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OverlayConfig {
    pub capture_region: Option<CaptureRegion>,
    pub ocr_model_path: PathBuf,
    pub mt_model_path: PathBuf,
    pub hotkeys: HotkeyConfig,
    pub opacity: f32,
    pub min_confidence: f32,
    pub cache_capacity: usize,
}

impl Default for OverlayConfig {
    fn default() -> Self {
        Self {
            capture_region: None,
            ocr_model_path: PathBuf::from("models/paddleocr_v5.onnx"),
            mt_model_path: PathBuf::from("models/marian_en_ar"),
            hotkeys: HotkeyConfig::default(),
            opacity: 0.85,
            min_confidence: 0.50,
            cache_capacity: 2048,
        }
    }
}

impl OverlayConfig {
    pub fn validate(&self) -> Result<()> {
        if let Some(region) = &self.capture_region {
            region.validate()?;
        }
        ensure!(
            !self.ocr_model_path.as_os_str().is_empty(),
            "ocr_model_path must not be empty"
        );
        ensure!(
            !self.mt_model_path.as_os_str().is_empty(),
            "mt_model_path must not be empty"
        );
        ensure!(
            (0.0..=1.0).contains(&self.opacity) && self.opacity.is_finite(),
            "opacity must be a finite value in [0.0, 1.0], got {}",
            self.opacity
        );
        ensure!(
            (0.0..=1.0).contains(&self.min_confidence) && self.min_confidence.is_finite(),
            "min_confidence must be a finite value in [0.0, 1.0], got {}",
            self.min_confidence
        );
        ensure!(self.cache_capacity > 0, "cache_capacity must be > 0");
        Ok(())
    }
}

/// Raw captured game frame in BGRA8 pixel format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CapturedFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub timestamp_ms: u64,
}

/// Single text detection produced by the OCR engine.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OcrBox {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub text: String,
    pub confidence: f32,
}

/// OCR bounding box paired with its translated Arabic text for rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranslatedOverlayBox {
    pub rect: OcrBox,
    pub translated: String,
}

pub trait ScreenCapturer {
    fn capture(&mut self, region: Option<CaptureRegion>) -> Result<CapturedFrame>;
}

pub trait OcrRecognizer {
    fn recognize(&mut self, frame: &CapturedFrame) -> Result<Vec<OcrBox>>;
}

pub trait Translator {
    fn translate(&mut self, text: &str) -> Result<String>;

    fn translate_batch(&mut self, texts: &[&str]) -> Result<Vec<String>> {
        texts.iter().map(|t| self.translate(t)).collect()
    }
}

pub trait OverlayRenderer {
    fn render(&mut self, boxes: &[TranslatedOverlayBox], opacity: f32) -> Result<()>;
    fn set_visible(&mut self, visible: bool) -> Result<()>;
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheStats {
    pub hits: u64,
    pub misses: u64,
    pub frame_skips: u64,
}

#[derive(Debug, Clone)]
pub struct TranslationCache {
    capacity: usize,
    entries: HashMap<String, String>,
    order: VecDeque<String>,
    stats: CacheStats,
}

impl TranslationCache {
    pub fn new(capacity: usize) -> Result<Self> {
        ensure!(capacity > 0, "TranslationCache capacity must be > 0");
        Ok(Self {
            capacity,
            entries: HashMap::with_capacity(capacity),
            order: VecDeque::with_capacity(capacity),
            stats: CacheStats::default(),
        })
    }

    pub fn normalize_key(text: &str) -> String {
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    pub fn get(&mut self, source: &str) -> Option<&str> {
        let key = Self::normalize_key(source);
        if self.entries.contains_key(&key) {
            self.stats.hits += 1;
            self.entries.get(&key).map(String::as_str)
        } else {
            self.stats.misses += 1;
            None
        }
    }

    pub fn insert(&mut self, source: &str, translated: String) {
        let key = Self::normalize_key(source);
        if key.is_empty() {
            return;
        }
        if self.entries.contains_key(&key) {
            self.entries.insert(key, translated);
            return;
        }
        if self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            }
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, translated);
    }

    pub fn record_frame_skip(&mut self) {
        self.stats.frame_skips += 1;
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.stats = CacheStats::default();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn stats(&self) -> CacheStats {
        self.stats
    }
}

pub trait OverlayEngine {
    fn config(&self) -> &OverlayConfig;
    fn step(&mut self) -> Result<Vec<TranslatedOverlayBox>>;
    fn handle_hotkey(&mut self, hotkey: Hotkey) -> Result<()>;
    fn is_paused(&self) -> bool;
    fn is_visible(&self) -> bool;
}

pub struct Pipeline<C, O, T, R> {
    config: OverlayConfig,
    capturer: C,
    ocr: O,
    translator: T,
    renderer: R,
    cache: TranslationCache,
    paused: bool,
    visible: bool,
    last_frame_signature: Option<u64>,
    last_output: Vec<TranslatedOverlayBox>,
}

impl<C, O, T, R> Pipeline<C, O, T, R>
where
    C: ScreenCapturer,
    O: OcrRecognizer,
    T: Translator,
    R: OverlayRenderer,
{
    pub fn new(
        config: OverlayConfig,
        capturer: C,
        ocr: O,
        translator: T,
        renderer: R,
    ) -> Result<Self> {
        config.validate()?;
        let cache = TranslationCache::new(config.cache_capacity)?;
        Ok(Self {
            config,
            capturer,
            ocr,
            translator,
            renderer,
            cache,
            paused: false,
            visible: true,
            last_frame_signature: None,
            last_output: Vec::new(),
        })
    }

    pub fn cache_stats(&self) -> CacheStats {
        self.cache.stats()
    }

    fn frame_signature(boxes: &[OcrBox]) -> u64 {
        const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
        const FNV_PRIME: u64 = 0x0100_0000_01b3;

        let mut hash = FNV_OFFSET;
        let mut feed = |bytes: &[u8]| {
            for &b in bytes {
                hash ^= u64::from(b);
                hash = hash.wrapping_mul(FNV_PRIME);
            }
        };

        for b in boxes {
            feed(&b.x.to_le_bytes());
            feed(&b.y.to_le_bytes());
            feed(&b.w.to_le_bytes());
            feed(&b.h.to_le_bytes());
            let norm = TranslationCache::normalize_key(&b.text);
            feed(norm.as_bytes());
            feed(&[0xff]);
        }
        hash
    }
}

impl<C, O, T, R> OverlayEngine for Pipeline<C, O, T, R>
where
    C: ScreenCapturer,
    O: OcrRecognizer,
    T: Translator,
    R: OverlayRenderer,
{
    fn config(&self) -> &OverlayConfig {
        &self.config
    }

    fn step(&mut self) -> Result<Vec<TranslatedOverlayBox>> {
        if self.paused {
            return Ok(Vec::new());
        }

        let frame = self
            .capturer
            .capture(self.config.capture_region)
            .context("screen capture failed")?;

        let raw_boxes = self
            .ocr
            .recognize(&frame)
            .context("OCR recognition failed")?;

        let filtered: Vec<OcrBox> = raw_boxes
            .into_iter()
            .filter(|b| {
                b.confidence >= self.config.min_confidence
                    && !TranslationCache::normalize_key(&b.text).is_empty()
            })
            .collect();

        let signature = Self::frame_signature(&filtered);
        if self.last_frame_signature == Some(signature) {
            self.cache.record_frame_skip();
            if self.visible {
                self.renderer
                    .render(&self.last_output, self.config.opacity)
                    .context("overlay render failed")?;
            }
            return Ok(self.last_output.clone());
        }

        let mut output = Vec::with_capacity(filtered.len());
        for ocr_box in filtered {
            let translated = if let Some(cached) = self.cache.get(&ocr_box.text) {
                cached.to_owned()
            } else {
                let normalized = TranslationCache::normalize_key(&ocr_box.text);
                let ar = self
                    .translator
                    .translate(&normalized)
                    .with_context(|| format!("translation failed for \"{normalized}\""))?;
                self.cache.insert(&normalized, ar.clone());
                ar
            };
            output.push(TranslatedOverlayBox {
                rect: ocr_box,
                translated,
            });
        }

        self.last_frame_signature = Some(signature);
        self.last_output = output.clone();

        if self.visible {
            self.renderer
                .render(&output, self.config.opacity)
                .context("overlay render failed")?;
        }

        Ok(output)
    }

    fn handle_hotkey(&mut self, hotkey: Hotkey) -> Result<()> {
        if hotkey == self.config.hotkeys.toggle_overlay {
            self.visible = !self.visible;
            self.renderer
                .set_visible(self.visible)
                .context("failed to toggle overlay visibility")?;
        } else if hotkey == self.config.hotkeys.toggle_capture {
            self.paused = !self.paused;
        }
        Ok(())
    }

    fn is_paused(&self) -> bool {
        self.paused
    }

    fn is_visible(&self) -> bool {
        self.visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct MockCapturer;
    impl ScreenCapturer for MockCapturer {
        fn capture(&mut self, _region: Option<CaptureRegion>) -> Result<CapturedFrame> {
            Ok(CapturedFrame {
                width: 1280,
                height: 720,
                bgra: vec![0; 16],
                timestamp_ms: 1_000,
            })
        }
    }

    struct MockOcr {
        frames: Vec<Vec<OcrBox>>,
        idx: usize,
    }
    impl OcrRecognizer for MockOcr {
        fn recognize(&mut self, _frame: &CapturedFrame) -> Result<Vec<OcrBox>> {
            let out = self.frames.get(self.idx).cloned().unwrap_or_default();
            self.idx += 1;
            Ok(out)
        }
    }

    struct MockTranslator {
        calls: usize,
    }
    impl Translator for MockTranslator {
        fn translate(&mut self, text: &str) -> Result<String> {
            self.calls += 1;
            Ok(format!("[ar] {text}"))
        }
    }

    struct MockRenderer {
        visible: bool,
        render_count: usize,
    }
    impl OverlayRenderer for MockRenderer {
        fn render(&mut self, _boxes: &[TranslatedOverlayBox], _opacity: f32) -> Result<()> {
            self.render_count += 1;
            Ok(())
        }
        fn set_visible(&mut self, visible: bool) -> Result<()> {
            self.visible = visible;
            Ok(())
        }
    }

    #[test]
    fn cache_evicts_oldest_when_full() {
        let mut cache = TranslationCache::new(2).unwrap();
        cache.insert("Start Game", "ابدأ اللعبة".into());
        cache.insert("Settings", "الإعدادات".into());
        cache.insert("Exit", "خروج".into());

        assert_eq!(cache.len(), 2);
        assert!(cache.get("Start Game").is_none());
        assert_eq!(cache.get("Settings"), Some("الإعدادات"));
        assert_eq!(cache.get("  Exit  "), Some("خروج"));
    }

    #[test]
    fn pipeline_deduplicates_identical_frames_and_handles_hotkeys() {
        let box1 = OcrBox {
            x: 100,
            y: 200,
            w: 300,
            h: 40,
            text: "New Quest".into(),
            confidence: 0.96,
        };
        let box2 = OcrBox {
            x: 100,
            y: 200,
            w: 300,
            h: 40,
            text: "Quest Completed".into(),
            confidence: 0.94,
        };

        let ocr = MockOcr {
            frames: vec![vec![box1.clone()], vec![box1], vec![box2]],
            idx: 0,
        };
        let mut pipeline = Pipeline::new(
            OverlayConfig::default(),
            MockCapturer,
            ocr,
            MockTranslator { calls: 0 },
            MockRenderer {
                visible: true,
                render_count: 0,
            },
        )
        .unwrap();

        let first = pipeline.step().unwrap();
        assert_eq!(first.len(), 1);
        assert_eq!(first[0].translated, "[ar] New Quest");

        let second = pipeline.step().unwrap();
        assert_eq!(second, first);
        assert_eq!(pipeline.cache_stats().frame_skips, 1);
        assert_eq!(pipeline.translator.calls, 1);

        let third = pipeline.step().unwrap();
        assert_eq!(third[0].translated, "[ar] Quest Completed");
        assert_eq!(pipeline.translator.calls, 2);

        pipeline.handle_hotkey(Hotkey::F8).unwrap();
        assert!(!pipeline.is_visible());
        pipeline.handle_hotkey(Hotkey::F9).unwrap();
        assert!(pipeline.is_paused());
        assert!(pipeline.step().unwrap().is_empty());
    }
}
