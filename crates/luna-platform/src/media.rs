//! Lo que Windows sabe leer por su cuenta: las imágenes de los códecs instalados (HEIC, AVIF,
//! JPEG XR, RAW de cámaras…), las páginas de los PDF, los datos de las canciones y los vídeos,
//! y las propiedades de los archivos. Y poner en marcha un trozo de una canción.
//!
//! Salvo [`AudioClip`], se llaman desde un hilo con [`crate::ComGuard`].

use crate::RgbaImage;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};

/// Una imagen ya derecha (con su orientación EXIF puesta); `full` es lo que mide la de verdad.
pub struct Decoded {
    pub image: RgbaImage,
    pub full: (u32, u32),
}

/// Lee una imagen con los códecs de Windows; `None` si ninguno la conoce o está dañada. Con
/// `max` > 0, reducida para que no mida más de eso de lado.
pub fn decode_image(path: &Path, max: u32) -> Option<Decoded> {
    imp::decode_image(path, max)
}

/// Lo que mide una imagen, sin leerla entera, y su orientación EXIF (de 1 a 8).
pub fn image_size(path: &Path) -> Option<((u32, u32), u16)> {
    imp::image_size(path)
}

/// Una página de un PDF, y cuántas tiene.
pub struct PdfPage {
    pub image: RgbaImage,
    pub pages: u32,
}

/// Dibuja la página `page` (desde 0) lo más grande que quepa en `fit`; `None` si está dañado,
/// vacío o protegido con contraseña.
pub fn pdf_page(path: &Path, page: u32, fit: (u32, u32)) -> Option<PdfPage> {
    imp::pdf_page(path, page, fit)
}

/// Renderiza sin consultar el número de páginas, para miniaturas y páginas sucesivas.
pub fn pdf_raster(path: &Path, page: u32, fit: (u32, u32)) -> Option<RgbaImage> {
    #[cfg(windows)]
    { pdf_page(path, page, fit).map(|p| p.image) }
    #[cfg(not(windows))]
    { imp::pdf_raster(path, page, fit) }
}

/// Lo que se sabe de una canción o un vídeo. Los ceros y los textos vacíos son «no se sabe».
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MediaInfo {
    /// En segundos.
    pub duration: f64,
    pub video: Vec<VideoTrack>,
    pub audio: Vec<AudioTrack>,
    /// De cada pista de subtítulos, su idioma y su formato.
    pub subtitles: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct VideoTrack {
    pub codec: String,
    /// «High», «Main 10», «LC»…
    pub profile: String,
    pub size: (u32, u32),
    /// La forma de cada punto (1, 1 en casi todos).
    pub pixel: (u32, u32),
    pub fps: f64,
    /// Bits por segundo.
    pub bitrate: u64,
    /// Bits por color.
    pub depth: u32,
    pub hdr: Option<Hdr>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hdr {
    Pq,
    Hlg,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AudioTrack {
    pub codec: String,
    /// «High», «Main 10», «LC»…
    pub profile: String,
    pub channels: u32,
    /// Muestras por segundo.
    pub rate: u32,
    pub bitrate: u64,
    pub depth: u32,
    pub language: String,
}

/// Lee los datos de una canción o un vídeo, sin descodificar nada; `None` si no lo es.
pub fn media_info(path: &Path) -> Option<MediaInfo> {
    imp::media_info(path)
}

/// Las propiedades de un archivo que conoce Windows (las de la pestaña «Detalles» del
/// Explorador), por su nombre (`System.Title`…).
pub struct Details(#[allow(dead_code)] imp::Store);

impl Details {
    pub fn open(path: &Path) -> Option<Details> {
        imp::open_store(path).map(Details)
    }

    /// Como lo escribe Windows, en su idioma; vacío si no la tiene.
    pub fn text(&self, name: &str) -> String {
        imp::text(&self.0, name)
    }

    /// En segundos Unix.
    pub fn time(&self, name: &str) -> Option<i64> {
        imp::time(&self.0, name)
    }
}

/// Cómo va un fragmento.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ClipNow {
    pub state: ClipState,
    /// En qué segundo de la canción empieza, y cuánto dura.
    pub start: f64,
    pub length: f64,
    /// Cuánto lleva.
    pub at: f64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ClipState {
    #[default]
    Loading,
    Playing,
    Paused,
    Finished,
    Failed,
}

enum ClipOrder {
    Pause(bool),
    Stop,
}

/// Un fragmento de una canción, que empieza a sonar solo. Al soltarlo se apaga, sin esperar a
/// nada: de eso se encarga su hilo.
pub struct AudioClip {
    now: Arc<Mutex<ClipNow>>,
    orders: mpsc::Sender<ClipOrder>,
}

/// Qué trozo de una canción de `total` segundos suena: el de en medio, si es larga.
fn fragment(total: f64, seconds: f64) -> (f64, f64) {
    if total <= 0.0 {
        return (0.0, seconds);
    }
    let start = if total > seconds + 2.0 { (total - seconds) / 2.0 } else { 0.0 };
    (start, seconds.min(total - start))
}

/// El volumen (de 0 a 1) cuando lleva `at` de `length` segundos: entra y sale poco a poco.
fn fade(at: f64, length: f64) -> f64 {
    let out = (length / 4.0).min(2.0).max(0.01);
    (at / 0.25).min((length - at) / out).clamp(0.0, 1.0)
}

impl AudioClip {
    /// `volume`: de 0 a 1. `wake` se llama cuando empieza, acaba o falla.
    pub fn new(path: &Path, mime: &str, seconds: f64, volume: f64, wake: Arc<dyn Fn() + Send + Sync>) -> AudioClip {
        let now = Arc::new(Mutex::new(ClipNow::default()));
        let (tx, rx) = mpsc::channel();
        let (shared, path, mime) = (now.clone(), path.to_path_buf(), mime.to_string());
        std::thread::spawn(move || {
            let ok = imp::play(&path, &mime, seconds, volume, &shared, &rx, &wake);
            let mut n = shared.lock().unwrap();
            if !matches!(n.state, ClipState::Finished) {
                n.state = if ok { ClipState::Finished } else { ClipState::Failed };
            }
            drop(n);
            wake();
        });
        AudioClip { now, orders: tx }
    }

    pub fn now(&self) -> ClipNow {
        *self.now.lock().unwrap()
    }

    pub fn pause(&self, on: bool) {
        let mut n = self.now.lock().unwrap();
        match n.state {
            ClipState::Playing if on => n.state = ClipState::Paused,
            ClipState::Paused if !on => n.state = ClipState::Playing,
            _ => return,
        }
        let _ = self.orders.send(ClipOrder::Pause(on));
    }
}

impl Drop for AudioClip {
    fn drop(&mut self) {
        let _ = self.orders.send(ClipOrder::Stop);
    }
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Once;
    use std::time::{Duration, Instant};
    use windows::core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
    use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Graphics::Imaging::BitmapEncoder;
    use windows::Media::Core::MediaSource;
    use windows::Media::Playback::MediaPlayer;
    use windows::Storage::FileAccessMode;
    use windows::Storage::Streams::{IRandomAccessStream, InMemoryRandomAccessStream};
    use windows::Win32::Foundation::{GENERIC_READ, PROPERTYKEY};
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::Media::MediaFoundation::*;
    use windows::Win32::System::Com::StructuredStorage::{PropVariantToDouble, PropVariantToFileTime, PROPVARIANT};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IStream, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
    use windows::Win32::System::Variant::{PSTF_UTC, VT_EMPTY, VT_UI2};
    use windows::Win32::System::WinRT::{CreateRandomAccessStreamOnFile, CreateStreamOverRandomAccessStream};
    use windows::Win32::UI::Shell::PropertiesSystem::*;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    // -----------------------------------------------------------------------
    // Imágenes

    fn factory() -> Option<IWICImagingFactory> {
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
    }

    /// La orientación EXIF (1…8) que le falta a la imagen; 1 si no la dice. Las HEIC y las AVIF
    /// ya salen derechas, aunque lo digan.
    unsafe fn orientation(decoder: &IWICBitmapDecoder, frame: &IWICBitmapFrameDecode) -> u16 {
        unsafe {
            if decoder.GetContainerFormat().is_ok_and(|f| f == GUID_ContainerFormatHeif) {
                return 1;
            }
            let Ok(reader) = frame.GetMetadataQueryReader() else { return 1 };
            let mut v = Default::default();
            if reader.GetMetadataByName(w!("System.Photo.Orientation"), &mut v).is_err() {
                return 1;
            }
            if v.vt() == VT_UI2 { v.Anonymous.Anonymous.Anonymous.uiVal } else { 1 }
        }
    }

    /// Los puntos de una imagen.
    unsafe fn pixels(source: &IWICBitmapSource) -> Option<RgbaImage> {
        unsafe {
            let (mut w, mut h) = (0, 0);
            source.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 {
                return None;
            }
            let mut pixels = vec![0u8; w as usize * h as usize * 4];
            // Por tramos, que lo que se pide de una vez no pase de 4 GB.
            let stride = w * 4;
            let step = (64 * 1024 * 1024 / stride).clamp(1, h);
            for (i, part) in pixels.chunks_mut((stride * step) as usize).enumerate() {
                let y = i as u32 * step;
                let rect = WICRect { X: 0, Y: y as i32, Width: w as i32, Height: step.min(h - y) as i32 };
                source.CopyPixels(&rect, stride, part).ok()?;
            }
            Some(RgbaImage { width: w, height: h, pixels })
        }
    }

    pub fn image_size(path: &Path) -> Option<((u32, u32), u16)> {
        let name = wide(path);
        unsafe {
            let decoder = factory()?.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            (w > 0 && h > 0).then(|| ((w, h), orientation(&decoder, &frame)))
        }
    }

    pub fn decode_image(path: &Path, max: u32) -> Option<Decoded> {
        let name = wide(path);
        unsafe {
            let factory = factory()?;
            let decoder = factory.CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let (mut w, mut h) = (0, 0);
            frame.GetSize(&mut w, &mut h).ok()?;
            if w == 0 || h == 0 || (max == 0 && u64::from(w) * u64::from(h) > 500_000_000) {
                return None;
            }
            let turn = match orientation(&decoder, &frame) {
                2 => WICBitmapTransformFlipHorizontal,
                3 => WICBitmapTransformRotate180,
                4 => WICBitmapTransformFlipVertical,
                // Las que van en diagonal. Windows voltea primero y gira después.
                5 => WICBitmapTransformOptions(WICBitmapTransformRotate270.0 | WICBitmapTransformFlipHorizontal.0),
                6 => WICBitmapTransformRotate90,
                7 => WICBitmapTransformOptions(WICBitmapTransformRotate90.0 | WICBitmapTransformFlipHorizontal.0),
                8 => WICBitmapTransformRotate270,
                _ => WICBitmapTransformRotate0,
            };
            let side = (turn.0 & WICBitmapTransformRotate90.0) != 0;
            let full = if side { (h, w) } else { (w, h) };

            let mut source: IWICBitmapSource = frame.cast().ok()?;
            if max > 0 && w.max(h) > max {
                let k = f64::from(max) / f64::from(w.max(h));
                let fit = |v: u32| ((f64::from(v) * k).round() as u32).max(1);
                // Las fotos se reducen mientras se leen; lo demás (con transparencia, con paleta) hay
                // que ponerlo antes de una manera en la que se pueda.
                if ![GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat8bppGray].contains(&frame.GetPixelFormat().ok()?) {
                    source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPBGRA, &source).ok()?;
                }
                let scaler = factory.CreateBitmapScaler().ok()?;
                scaler.Initialize(&source, fit(w), fit(h), WICBitmapInterpolationModeFant).ok()?;
                source = scaler.into();
            }
            // Al final: al reducir, Windows puede cambiar el orden de los colores.
            source = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &source).ok()?;
            if turn != WICBitmapTransformRotate0 {
                // Girar pide los puntos salteados: que estén ya todos leídos.
                let ready = factory.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad).ok()?;
                let rotator = factory.CreateBitmapFlipRotator().ok()?;
                rotator.Initialize(&ready, turn).ok()?;
                source = rotator.into();
            }
            Some(Decoded { image: pixels(&source)?, full })
        }
    }

    // -----------------------------------------------------------------------
    // PDF

    fn open_stream(path: &Path) -> windows::core::Result<IRandomAccessStream> {
        let name = wide(path);
        unsafe { CreateRandomAccessStreamOnFile(PCWSTR(name.as_ptr()), FileAccessMode::Read.0 as u32) }
    }

    pub fn pdf_page(path: &Path, page: u32, fit: (u32, u32)) -> Option<PdfPage> {
        let doc = PdfDocument::LoadFromStreamAsync(&open_stream(path).ok()?).ok()?.join().ok()?;
        let pages = doc.PageCount().ok()?;
        let p = doc.GetPage(page.min(pages.checked_sub(1)?)).ok()?;
        let size = p.Size().ok()?;
        if !(size.Width > 0.0 && size.Height > 0.0) {
            return None;
        }
        let k = (fit.0 as f32 / size.Width).min(fit.1 as f32 / size.Height);
        let options = PdfPageRenderOptions::new().ok()?;
        options.SetDestinationWidth(((size.Width * k).round() as u32).max(1)).ok()?;
        options.SetDestinationHeight(((size.Height * k).round() as u32).max(1)).ok()?;
        options.SetBitmapEncoderId(BitmapEncoder::BmpEncoderId().ok()?).ok()?;
        let out = InMemoryRandomAccessStream::new().ok()?;
        p.RenderWithOptionsToStreamAsync(&out, &options).ok()?.join().ok()?;
        unsafe {
            let stream: IStream = CreateStreamOverRandomAccessStream(&out).ok()?;
            let decoder = factory()?.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = decoder.GetFrame(0).ok()?;
            let source: IWICBitmapSource = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &frame).ok()?;
            Some(PdfPage { image: pixels(&source)?, pages })
        }
    }

    // -----------------------------------------------------------------------
    // Canciones y vídeos

    /// El nombre de un códec: casi todos llevan en el identificador cuatro letras (los de vídeo)
    /// o un número (los de audio).
    fn video_codec(id: GUID) -> String {
        if id == MFVideoFormat_MPEG2 {
            return "MPEG-2".into();
        }
        let four: String = id.data1.to_le_bytes().iter().map(|b| if b.is_ascii_graphic() { *b as char } else { ' ' }).collect();
        let four = four.trim().to_uppercase();
        match four.as_str() {
            "H264" | "AVC1" | "X264" => "H.264 (AVC)".into(),
            "HEVC" | "HVC1" | "HEV1" | "H265" | "HEVS" => "H.265 (HEVC)".into(),
            "VVC1" | "VVI1" => "H.266 (VVC)".into(),
            "AV01" => "AV1".into(),
            "VP80" => "VP8".into(),
            "VP90" => "VP9".into(),
            "MP4V" | "M4S2" | "MP4S" | "XVID" | "DIVX" | "DX50" => "MPEG-4 Visual".into(),
            "MP43" | "DIV3" => "MS-MPEG4".into(),
            "MPG1" => "MPEG-1".into(),
            "APCN" | "APCH" | "APCS" | "APCO" | "AP4H" | "AP4X" => "ProRes".into(),
            "THEO" => "Theora".into(),
            "MJPG" => "Motion JPEG".into(),
            "WMV1" | "WMV2" | "WMV3" => format!("WMV {}", &four[3..]),
            "WVC1" => "VC-1".into(),
            "" => String::new(),
            _ => four,
        }
    }

    fn audio_codec(id: GUID) -> String {
        let named = [
            (MFAudioFormat_Dolby_AC3, "AC-3"), (MFAudioFormat_Dolby_AC3_SPDIF, "AC-3"), (MFAudioFormat_Dolby_DDPlus, "E-AC-3"),
            (MFAudioFormat_Vorbis, "Vorbis"), (MFAudioFormat_DTS_RAW, "DTS"), (MFAudioFormat_DTS_HD, "DTS-HD"), (MFAudioFormat_LPCM, "PCM"),
        ];
        if let Some((_, name)) = named.iter().find(|n| n.0 == id) {
            return (*name).into();
        }
        match id.data1 {
            0x0001 | 0x0003 => "PCM",
            0x0050 => "MP2",
            0x0055 => "MP3",
            0x00FF | 0x1600 | 0x1602 | 0x1610 => "AAC",
            0x0160 | 0x0161 => "WMA",
            0x0162 => "WMA Pro",
            0x0163 => "WMA Lossless",
            0x2000 => "AC-3",
            0x2001 | 0x0008 => "DTS",
            0x6C61 => "ALAC",
            0x704F => "Opus",
            0x7361 | 0x7362 => "AMR",
            0xF1AC => "FLAC",
            _ => "",
        }
        .into()
    }

    /// El perfil de un vídeo, y los bits de cada color, que van con él.
    fn video_profile(codec: &str, profile: u32) -> (&'static str, u32) {
        match (codec, profile) {
            ("H.264 (AVC)", 66) => ("Baseline", 8),
            ("H.264 (AVC)", 77) => ("Main", 8),
            ("H.264 (AVC)", 88) => ("Extended", 8),
            ("H.264 (AVC)", 100) => ("High", 8),
            ("H.264 (AVC)", 110) => ("High 10", 10),
            ("H.264 (AVC)", 122) => ("High 4:2:2", 0),
            ("H.264 (AVC)", 244) => ("High 4:4:4", 0),
            ("H.265 (HEVC)", 1) => ("Main", 8),
            ("H.265 (HEVC)", 2) => ("Main 10", 10),
            ("H.265 (HEVC)", 3) => ("Main 12", 12),
            ("H.265 (HEVC)", 4) => ("Main 4:2:2 10", 10),
            ("H.265 (HEVC)", 6) => ("Main 4:4:4", 8),
            ("H.265 (HEVC)", 7) => ("Main 4:4:4 10", 10),
            ("VP9", 1) => ("Profile 0", 8),
            ("VP9", 2) => ("Profile 2", 10),
            ("VP9", 3) => ("Profile 2", 12),
            ("AV1", 1 | 3) => ("Main", 8),
            ("AV1", 2 | 4) => ("Main", 10),
            _ => ("", 0),
        }
    }

    fn aac_profile(level: u32) -> &'static str {
        match level {
            0x28..=0x2B | 0x50 | 0x51 => "LC",
            0x2C..=0x2F | 0x52..=0x55 => "HE-AAC",
            0x30..=0x33 => "HE-AACv2",
            _ => "",
        }
    }

    fn subtitles(id: GUID) -> &'static str {
        let named = [
            (MFSubtitleFormat_SRT, "SubRip"), (MFSubtitleFormat_SSA, "ASS"), (MFSubtitleFormat_PGS, "PGS"), (MFSubtitleFormat_VobSub, "VobSub"),
            (MFSubtitleFormat_WebVTT, "WebVTT"), (MFSubtitleFormat_TTML, "TTML"), (MFSubtitleFormat_XML, "TTML"),
        ];
        named.iter().find(|n| n.0 == id).map_or("", |n| n.1)
    }

    /// Dos números guardados en uno (ancho y alto, o una fracción).
    fn pair(t: &IMFMediaType, key: &GUID) -> (u32, u32) {
        let v = unsafe { t.GetUINT64(key) }.unwrap_or(0);
        ((v >> 32) as u32, v as u32)
    }

    pub fn media_info(path: &Path) -> Option<MediaInfo> {
        static START: Once = Once::new();
        START.call_once(|| {
            let _ = unsafe { MFStartup(MF_VERSION, MFSTARTUP_LITE) };
        });
        let name = wide(path);
        let mut out = MediaInfo::default();
        unsafe {
            let reader = MFCreateSourceReaderFromURL(PCWSTR(name.as_ptr()), None::<&IMFAttributes>).ok()?;
            let source = MF_SOURCE_READER_MEDIASOURCE.0 as u32;
            if let Ok(v) = reader.GetPresentationAttribute(source, &MF_PD_DURATION) {
                out.duration = PropVariantToDouble(&v).unwrap_or(0.0) / 1e7;
            }
            for i in 0..64 {
                let Ok(t) = reader.GetNativeMediaType(i, 0) else { break };
                let (Ok(major), n) = (t.GetGUID(&MF_MT_MAJOR_TYPE), |k: &GUID| t.GetUINT32(k).unwrap_or(0)) else { continue };
                let kind = t.GetGUID(&MF_MT_SUBTYPE).unwrap_or_default();
                let language = || reader.GetPresentationAttribute(i, &MF_SD_LANGUAGE).ok().map(|v| v.to_string()).unwrap_or_default();
                if major == MFMediaType_Video {
                    let (num, den) = pair(&t, &MF_MT_FRAME_RATE);
                    let codec = video_codec(kind);
                    let (profile, depth) = video_profile(&codec, n(&MF_MT_VIDEO_PROFILE));
                    out.video.push(VideoTrack {
                        codec,
                        profile: profile.into(),
                        size: pair(&t, &MF_MT_FRAME_SIZE),
                        pixel: pair(&t, &MF_MT_PIXEL_ASPECT_RATIO),
                        fps: if den > 0 { f64::from(num) / f64::from(den) } else { 0.0 },
                        bitrate: n(&MF_MT_AVG_BITRATE).into(),
                        depth,
                        hdr: match n(&MF_MT_TRANSFER_FUNCTION) as i32 {
                            x if x == MFVideoTransFunc_2084.0 => Some(Hdr::Pq),
                            x if x == MFVideoTransFunc_HLG.0 => Some(Hdr::Hlg),
                            _ => None,
                        },
                    });
                } else if major == MFMediaType_Audio {
                    let codec = audio_codec(kind);
                    out.audio.push(AudioTrack {
                        profile: if codec == "AAC" { aac_profile(n(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION)).into() } else { String::new() },
                        depth: if ["PCM", "FLAC", "ALAC", "WMA Lossless"].contains(&codec.as_str()) { n(&MF_MT_AUDIO_BITS_PER_SAMPLE) } else { 0 },
                        codec,
                        channels: n(&MF_MT_AUDIO_NUM_CHANNELS),
                        rate: n(&MF_MT_AUDIO_SAMPLES_PER_SECOND),
                        bitrate: u64::from(n(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND)) * 8,
                        language: language(),
                    });
                } else if major == MFMediaType_Subtitle || major == MFMediaType_SAMI {
                    out.subtitles.push((language(), subtitles(kind).into()));
                }
            }
        }
        (!out.video.is_empty() || !out.audio.is_empty()).then_some(out)
    }

    // -----------------------------------------------------------------------
    // Propiedades

    pub type Store = IPropertyStore;

    pub fn open_store(path: &Path) -> Option<Store> {
        let name = wide(path);
        unsafe { SHGetPropertyStoreFromParsingName(PCWSTR(name.as_ptr()), None, GPS_BESTEFFORT).ok() }
    }

    fn value(s: &Store, name: &str) -> Option<(PROPERTYKEY, PROPVARIANT)> {
        let mut key = PROPERTYKEY::default();
        unsafe {
            PSGetPropertyKeyFromName(&HSTRING::from(name), &mut key).ok()?;
            let v = s.GetValue(&key).ok()?;
            (v.vt() != VT_EMPTY).then_some((key, v))
        }
    }

    pub fn text(s: &Store, name: &str) -> String {
        let Some((key, v)) = value(s, name) else { return String::new() };
        unsafe {
            let Ok(p) = PSFormatForDisplayAlloc(&key, &v, PDFF_DEFAULT) else { return String::new() };
            let out = take(p);
            // Las fechas llevan marcas, que no se ven, de en qué sentido se leen.
            out.replace(['\u{200e}', '\u{200f}'], "").trim().to_string()
        }
    }

    unsafe fn take(p: PWSTR) -> String {
        unsafe {
            let s = if p.is_null() { String::new() } else { String::from_utf16_lossy(p.as_wide()) };
            CoTaskMemFree(Some(p.0 as *const _));
            s
        }
    }

    pub fn time(s: &Store, name: &str) -> Option<i64> {
        let (_, v) = value(s, name)?;
        let t = unsafe { PropVariantToFileTime(&v, PSTF_UTC) }.ok()?;
        let ticks = i64::from(t.dwHighDateTime) << 32 | i64::from(t.dwLowDateTime);
        Some(ticks / 10_000_000 - 11_644_473_600)
    }

    // -----------------------------------------------------------------------
    // Un fragmento de una canción

    /// Lo reproduce hasta que acaba o se manda parar; `false` si no se puede.
    pub fn play(path: &Path, mime: &str, seconds: f64, volume: f64, shared: &Mutex<ClipNow>, orders: &mpsc::Receiver<ClipOrder>, wake: &Arc<dyn Fn() + Send + Sync>) -> bool {
        // Libre de ventanas: el reproductor avisa desde sus propios hilos.
        let com = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
        let ok = play_in(path, mime, seconds, volume, shared, orders, wake);
        if com {
            unsafe { CoUninitialize() };
        }
        ok
    }

    fn play_in(path: &Path, mime: &str, seconds: f64, volume: f64, shared: &Mutex<ClipNow>, orders: &mpsc::Receiver<ClipOrder>, wake: &Arc<dyn Fn() + Send + Sync>) -> bool {
        let Ok((player, opened, failed)) = open_player(path, mime) else { return false };
        let done = follow(&player, &opened, &failed, seconds, volume, shared, orders, wake);
        let _ = player.Close();
        done.unwrap_or(false)
    }

    type Flag = Arc<AtomicBool>;

    fn open_player(path: &Path, mime: &str) -> windows::core::Result<(MediaPlayer, Flag, Flag)> {
        let player = MediaPlayer::new()?;
        // Que no salga en los controles multimedia de Windows ni responda a sus teclas.
        player.CommandManager()?.SetIsEnabled(false)?;
        player.SetAutoPlay(false)?;
        player.SetVolume(0.0)?;
        let (opened, failed) = (Flag::default(), Flag::default());
        let (o, f) = (opened.clone(), failed.clone());
        player.MediaOpened(&TypedEventHandler::new(move |_, _| {
            o.store(true, Ordering::SeqCst);
            Ok(())
        }))?;
        player.MediaFailed(&TypedEventHandler::new(move |_, _| {
            f.store(true, Ordering::SeqCst);
            Ok(())
        }))?;
        player.SetSource(&MediaSource::CreateFromStream(&open_stream(path)?, &HSTRING::from(mime))?)?;
        Ok((player, opened, failed))
    }

    #[allow(clippy::too_many_arguments)]
    fn follow(player: &MediaPlayer, opened: &Flag, failed: &Flag, seconds: f64, volume: f64, shared: &Mutex<ClipNow>, orders: &mpsc::Receiver<ClipOrder>, wake: &Arc<dyn Fn() + Send + Sync>) -> windows::core::Result<bool> {
        let ms = Duration::from_millis;
        let begin = Instant::now();
        while !opened.load(Ordering::SeqCst) {
            // Soltarlo cierra el canal: es como mandar parar.
            let stop = !matches!(orders.recv_timeout(ms(10)), Err(mpsc::RecvTimeoutError::Timeout) | Ok(ClipOrder::Pause(_)));
            if stop || failed.load(Ordering::SeqCst) || begin.elapsed() > ms(20_000) {
                return Ok(stop);
            }
        }
        let session = player.PlaybackSession()?;
        let (start, length) = fragment(session.NaturalDuration()?.duration as f64 / 1e7, seconds);
        session.SetPosition(TimeSpan { duration: (start * 1e7) as i64 })?;
        player.Play()?;
        *shared.lock().unwrap() = ClipNow { state: ClipState::Playing, start, length, at: 0.0 };
        wake();
        let (mut last, mut since) = (-1.0, Instant::now());
        loop {
            let at = (session.Position()?.duration as f64 / 1e7 - start).clamp(0.0, length);
            let paused = {
                let mut n = shared.lock().unwrap();
                n.at = at;
                n.state == ClipState::Paused
            };
            if at != last || paused {
                (last, since) = (at, Instant::now());
            }
            // Si la canción se acaba antes de lo que decía, la posición deja de moverse.
            if failed.load(Ordering::SeqCst) || at >= length - 0.02 || since.elapsed() > ms(3000) {
                let _ = player.Pause();
                shared.lock().unwrap().state = ClipState::Finished;
                return Ok(true);
            }
            let level = volume * fade(at, length);
            player.SetVolume(level)?;
            let edge = !paused && fade(at + 0.15, length) < 1.0 || at < 0.3;
            match orders.recv_timeout(ms(if paused { 500 } else if edge { 15 } else { 100 })) {
                Ok(ClipOrder::Pause(true)) => player.Pause()?,
                Ok(ClipOrder::Pause(false)) => player.Play()?,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Ok(ClipOrder::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                    // Cortar en seco suena como un chasquido.
                    for k in (0..6).rev().filter(|_| !paused) {
                        player.SetVolume(level * f64::from(k) / 6.0)?;
                        std::thread::sleep(ms(10));
                    }
                    return Ok(true);
                }
            }
        }
    }

}

#[cfg(all(test, unix))]
mod unix_image_tests {
    use super::*;

    #[test]
    fn decode_png_and_thumbnail() {
        let path = std::env::temp_dir().join(format!("luna-image-{}.png", std::process::id()));
        image::RgbaImage::from_pixel(20, 10, image::Rgba([1, 2, 3, 255])).save(&path).unwrap();
        assert_eq!(image_size(&path), Some(((20, 10), 1)));
        let decoded = decode_image(&path, 8).unwrap();
        assert_eq!(decoded.full, (20, 10));
        assert_eq!((decoded.image.width, decoded.image.height), (8, 4));
        assert_eq!(decoded.image.pixels.len(), 8 * 4 * 4);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn render_pdf_page_when_poppler_is_available() {
        if std::process::Command::new("pdftoppm").arg("-v").output().is_err() || std::process::Command::new("pdfinfo").arg("-v").output().is_err() { return; }
        let path = std::env::temp_dir().join(format!("luna-pdf-{}.pdf", std::process::id()));
        let objects = ["<< /Type /Catalog /Pages 2 0 R >>", "<< /Type /Pages /Kids [3 0 R] /Count 1 >>", "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources << >> >>"];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (i, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{}\nendobj\n", i + 1, object));
        }
        let xref = pdf.len();
        pdf.push_str("xref\n0 4\n0000000000 65535 f \n");
        for offset in offsets { pdf.push_str(&format!("{offset:010} 00000 n \n")); }
        pdf.push_str(&format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n"));
        std::fs::write(&path, pdf).unwrap();
        let page = pdf_page(&path, 0, (200, 200)).unwrap();
        assert_eq!((page.pages, page.image.width, page.image.height), (1, 200, 100));
        assert!(pdf_page(&path, 1, (200, 200)).is_none());
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn read_audio_info_when_ffprobe_is_available() {
        if std::process::Command::new("ffprobe").arg("-version").output().is_err() { return; }
        let path = std::env::temp_dir().join(format!("luna-audio-{}.wav", std::process::id()));
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF"); wav.extend_from_slice(&8036u32.to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt "); wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&8000u32.to_le_bytes()); wav.extend_from_slice(&8000u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); wav.extend_from_slice(&8u16.to_le_bytes());
        wav.extend_from_slice(b"data"); wav.extend_from_slice(&8000u32.to_le_bytes()); wav.resize(8044, 128);
        std::fs::write(&path, wav).unwrap();
        let info = media_info(&path).unwrap();
        assert_eq!((info.audio[0].rate, info.audio[0].channels), (8000, 1));
        assert!((info.duration - 1.0).abs() < 0.01);
        if std::process::Command::new("mpv").arg("--version").output().is_ok() {
            let clip = AudioClip::new(&path, "audio/wav", 0.3, 0.0, Arc::new(|| {}));
            let start = std::time::Instant::now();
            while !matches!(clip.now().state, ClipState::Finished | ClipState::Failed) && start.elapsed() < std::time::Duration::from_secs(8) {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            assert_eq!(clip.now().state, ClipState::Finished);
        }
        std::fs::remove_file(path).unwrap();
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use image::{GenericImageView, ImageDecoder};

    pub type Store = ();

    pub fn decode_image(path: &Path, max: u32) -> Option<Decoded> {
        let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
        let mut decoder = reader.into_decoder().ok()?;
        let orientation = decoder.orientation().ok();
        let mut image = image::DynamicImage::from_decoder(decoder).ok()?;
        if let Some(orientation) = orientation { image.apply_orientation(orientation); }
        let full = image.dimensions();
        if max > 0 && (full.0 > max || full.1 > max) { image = image.thumbnail(max, max); }
        let image = image.into_rgba8();
        Some(Decoded { image: RgbaImage { width: image.width(), height: image.height(), pixels: image.into_raw() }, full })
    }
    pub fn image_size(path: &Path) -> Option<((u32, u32), u16)> {
        let reader = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
        let mut decoder = reader.into_decoder().ok()?;
        let size = decoder.dimensions();
        let orientation = decoder.orientation().map(|o| u16::from(o.to_exif())).unwrap_or(1);
        Some((size, orientation))
    }
    pub fn pdf_page(path: &Path, page: u32, fit: (u32, u32)) -> Option<PdfPage> {
        if fit.0 == 0 || fit.1 == 0 { return None; }
        let path = std::fs::canonicalize(path).ok()?;
        let info = std::process::Command::new("pdfinfo").env("LC_ALL", "C").arg(&path).output().ok()?;
        if !info.status.success() { return None; }
        let pages: u32 = String::from_utf8_lossy(&info.stdout).lines()
            .find_map(|line| line.strip_prefix("Pages:")?.trim().parse().ok())?;
        if page >= pages { return None; }
        Some(PdfPage { image: pdf_raster(&path, page, fit)?, pages })
    }

    pub fn pdf_raster(path: &Path, page: u32, fit: (u32, u32)) -> Option<RgbaImage> {
        if fit.0 == 0 || fit.1 == 0 { return None; }
        let path = std::fs::canonicalize(path).ok()?;
        let page = page.checked_add(1)?.to_string();
        let scale = fit.0.max(fit.1).min(4096).to_string();
        // PPM evita comprimir y descomprimir un PNG entre Poppler y Luna.
        let output = std::process::Command::new("pdftoppm")
            .args(["-f", &page, "-l", &page, "-singlefile", "-scale-to", &scale])
            .arg(path).output().ok()?;
        if !output.status.success() { return None; }
        let image = image::load_from_memory_with_format(&output.stdout, image::ImageFormat::Pnm).ok()?;
        let image = if image.width() > fit.0 || image.height() > fit.1 {
            image.thumbnail(fit.0, fit.1)
        } else {
            image
        }.into_rgba8();
        Some(RgbaImage { width: image.width(), height: image.height(), pixels: image.into_raw() })
    }

    pub fn media_info(path: &Path) -> Option<MediaInfo> {
        let output = std::process::Command::new("ffprobe").args(["-v", "error", "-show_streams", "-show_format", "-of", "json", "-i"]).arg(path).output().ok()?;
        if !output.status.success() || output.stdout.len() > 4 * 1024 * 1024 { return None; }
        let data: serde_json::Value = serde_json::from_slice(&output.stdout).ok()?;
        let number = |v: &serde_json::Value| v.as_u64().or_else(|| v.as_str()?.parse().ok()).unwrap_or(0);
        let text = |v: &serde_json::Value| v.as_str().unwrap_or("").to_string();
        let ratio = |s: &str| -> f64 {
            let Some((a, b)) = s.split_once('/') else { return s.parse().unwrap_or(0.0) };
            let a = a.parse::<f64>().unwrap_or(0.0);
            let b = b.parse::<f64>().unwrap_or(0.0);
            if b == 0.0 { 0.0 } else { a / b }
        };
        let mut info = MediaInfo::default();
        info.duration = data["format"]["duration"].as_str().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        for stream in data["streams"].as_array()? {
            match stream["codec_type"].as_str().unwrap_or("") {
                "video" => {
                    if number(&stream["disposition"]["attached_pic"]) != 0 { continue; }
                    let pixel = stream["sample_aspect_ratio"].as_str().and_then(|s| s.split_once(':'))
                        .and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))).unwrap_or((1, 1));
                    let hdr = match stream["color_transfer"].as_str() { Some("smpte2084") => Some(Hdr::Pq), Some("arib-std-b67") => Some(Hdr::Hlg), _ => None };
                    info.video.push(VideoTrack { codec: text(&stream["codec_name"]), profile: text(&stream["profile"]), size: (number(&stream["width"]) as u32, number(&stream["height"]) as u32), pixel, fps: ratio(stream["avg_frame_rate"].as_str().unwrap_or("0")), bitrate: number(&stream["bit_rate"]), depth: number(&stream["bits_per_raw_sample"]) as u32, hdr });
                }
                "audio" => info.audio.push(AudioTrack { codec: text(&stream["codec_name"]), profile: text(&stream["profile"]), channels: number(&stream["channels"]) as u32, rate: number(&stream["sample_rate"]) as u32, bitrate: number(&stream["bit_rate"]), depth: number(&stream["bits_per_raw_sample"]) as u32, language: text(&stream["tags"]["language"]) }),
                "subtitle" => info.subtitles.push((text(&stream["tags"]["language"]), text(&stream["codec_name"]))),
                _ => {}
            }
        }
        if info.video.is_empty() && info.audio.is_empty() { None } else { Some(info) }
    }
    pub fn open_store(_path: &Path) -> Option<Store> {
        None
    }
    pub fn text(_s: &Store, _name: &str) -> String {
        String::new()
    }
    pub fn time(_s: &Store, _name: &str) -> Option<i64> {
        None
    }
    pub fn play(path: &Path, _mime: &str, seconds: f64, volume: f64, shared: &Mutex<ClipNow>, orders: &mpsc::Receiver<ClipOrder>, wake: &Arc<dyn Fn() + Send + Sync>) -> bool {
        use std::process::Stdio;
        use std::time::{Duration, Instant};
        if !seconds.is_finite() || seconds <= 0.0 || !volume.is_finite() { return false; }
        let total = media_info(path).map_or(0.0, |i| i.duration);
        let (start, length) = fragment(total, seconds);
        let mut command = std::process::Command::new("mpv");
        command.args(["--no-config", "--no-video", "--no-terminal", "--input-terminal=no"])
            .arg(format!("--start={start}"))
            .arg(format!("--length={length}"))
            .arg(format!("--volume={}", volume.clamp(0.0, 1.0) * 100.0))
            .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if volume <= 0.0 { command.arg("--ao=null"); }
        command.arg("--").arg(path);
        let Ok(mut child) = command.spawn() else { return false };
        *shared.lock().unwrap() = ClipNow { state: ClipState::Playing, start, length, at: 0.0 };
        wake();
        let (mut at, mut last, mut paused) = (0.0f64, Instant::now(), false);
        loop {
            let now = Instant::now();
            if !paused { at += now.duration_since(last).as_secs_f64(); }
            last = now;
            shared.lock().unwrap().at = at.min(length);
            match child.try_wait() {
                Ok(Some(status)) => {
                    if status.success() { shared.lock().unwrap().state = ClipState::Finished; }
                    return status.success();
                }
                Err(_) => { let _ = child.kill(); let _ = child.wait(); return false; }
                Ok(None) => {}
            }
            match orders.recv_timeout(Duration::from_millis(100)) {
                Ok(ClipOrder::Pause(value)) => {
                    if let Some(pid) = i32::try_from(child.id()).ok().and_then(rustix::process::Pid::from_raw) {
                        let signal = if value { rustix::process::Signal::STOP } else { rustix::process::Signal::CONT };
                        if rustix::process::kill_process(pid, signal).is_ok() { paused = value; }
                    }
                }
                Ok(ClipOrder::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => { let _ = child.kill(); let _ = child.wait(); return true; }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }
}
