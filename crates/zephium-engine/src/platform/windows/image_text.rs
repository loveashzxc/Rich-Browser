//! The text of a picture the page already loaded, read by Windows on this
//! computer. The bytes come from the runtime's own copy of the resource:
//! nothing is fetched again and nothing is sent anywhere.

use std::sync::mpsc::{Receiver, TryRecvError};

use base64::Engine as _;
use serde_json::{json, Value};
use webview2_com::CallDevToolsProtocolMethodCompletedHandler;
use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2;
use windows::Globalization::Language;
use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::System::UserProfile::GlobalizationPreferences;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows_core::HSTRING;
use zephium_core::image_text::{ImageText, MAX_IMAGE_TEXT_CHARS};

/// The most of a picture's file that is taken, and of pixels decoded.
const MAX_BYTES: usize = 20 * 1024 * 1024;
const MAX_PIXELS: u64 = 40_000_000;

/// Reads the text of the picture at `source`, which the page of `core`
/// shows. The answer arrives on the receiver; a dropped sender means none.
pub(crate) fn read(core: &ICoreWebView2, source: &str) -> Receiver<ImageText> {
    let (done, answer) = std::sync::mpsc::channel();
    let recognized = move |bytes: Option<Vec<u8>>| {
        let Some(bytes) = bytes.filter(|bytes| !bytes.is_empty() && bytes.len() <= MAX_BYTES)
        else {
            let _ = done.send(ImageText::Unreadable);
            return;
        };
        std::thread::spawn(move || {
            let _ = done.send(recognize(&bytes).unwrap_or(ImageText::Unreadable));
        });
    };
    if let Some(data) = source.strip_prefix("data:") {
        recognized(data_bytes(data));
        return answer;
    }
    let (core, source) = (core.clone(), source.to_owned());
    // The page domain answers for resources only while it is enabled.
    call(&core.clone(), "Page.enable", json!({}), move |_| {
        let tree = core.clone();
        call(&tree, "Page.getResourceTree", json!({}), move |tree| {
            let frame = tree
                .as_ref()
                .and_then(|tree| frame_of(&tree["frameTree"], &source));
            let finish = {
                let core = core.clone();
                move |content: Option<Value>| {
                    call(&core, "Page.disable", json!({}), |_| {});
                    recognized(content.and_then(|content| {
                        let text = content["content"].as_str()?;
                        if text.len() > MAX_BYTES / 3 * 4 + 4 {
                            return None;
                        }
                        if content["base64Encoded"].as_bool()? {
                            base64::engine::general_purpose::STANDARD.decode(text).ok()
                        } else {
                            Some(text.as_bytes().to_vec())
                        }
                    }));
                }
            };
            match frame {
                Some(frame) => call(
                    &core,
                    "Page.getResourceContent",
                    json!({ "frameId": frame, "url": source }),
                    finish,
                ),
                None => finish(None),
            }
        });
    });
    answer
}

/// Whether the reading has ended, and with what.
pub(crate) fn poll(answer: &Receiver<ImageText>) -> Option<ImageText> {
    match answer.try_recv() {
        Ok(text) => Some(text),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(ImageText::Unreadable),
    }
}

fn call(
    core: &ICoreWebView2,
    method: &str,
    parameters: Value,
    then: impl FnOnce(Option<Value>) + 'static,
) {
    let handler =
        CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, answer| {
            then(
                result
                    .ok()
                    .and_then(|()| serde_json::from_str(&answer).ok()),
            );
            Ok(())
        }));
    // SAFETY: strings the call copies, and a handler it keeps.
    let _ = unsafe {
        core.CallDevToolsProtocolMethod(
            &HSTRING::from(method),
            &HSTRING::from(parameters.to_string()),
            &handler,
        )
    };
}

/// The frame of the tree that loaded `source`.
fn frame_of(node: &Value, source: &str) -> Option<String> {
    let has = node["resources"]
        .as_array()
        .is_some_and(|held| held.iter().any(|one| one["url"].as_str() == Some(source)));
    if has {
        return node["frame"]["id"].as_str().map(str::to_owned);
    }
    node["childFrames"]
        .as_array()?
        .iter()
        .find_map(|child| frame_of(child, source))
}

fn data_bytes(data: &str) -> Option<Vec<u8>> {
    let (kind, body) = data.split_once(',')?;
    if !kind.ends_with(";base64") || body.len() > MAX_BYTES / 3 * 4 + 4 {
        return None;
    }
    base64::engine::general_purpose::STANDARD.decode(body).ok()
}

fn recognize(bytes: &[u8]) -> windows_core::Result<ImageText> {
    // SAFETY: a thread of our own, which ends with this reading.
    let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
    let stream = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&stream)?;
    writer.WriteBytes(bytes)?;
    writer.StoreAsync()?.get()?;
    writer.DetachStream()?;
    stream.Seek(0)?;
    let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
    let (width, height) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
    // The header's own size, before a single pixel is decoded.
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Ok(ImageText::Unreadable);
    }
    let Ok(engine) = reader() else {
        return Ok(ImageText::NoLanguage(wanted_language()));
    };
    let longest = OcrEngine::MaxImageDimension()?;
    let transform = BitmapTransform::new()?;
    if width.max(height) > longest {
        let scale = f64::from(longest) / f64::from(width.max(height));
        transform.SetScaledWidth(((f64::from(width) * scale) as u32).max(1))?;
        transform.SetScaledHeight(((f64::from(height) * scale) as u32).max(1))?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
    }
    let bitmap = decoder
        .GetSoftwareBitmapTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Premultiplied,
            &transform,
            ExifOrientationMode::RespectExifOrientation,
            ColorManagementMode::DoNotColorManage,
        )?
        .get()?;
    let mut text = String::new();
    for line in engine.RecognizeAsync(&bitmap)?.get()?.Lines()? {
        text.push_str(&line.Text()?.to_string_lossy());
        text.push('\n');
    }
    let text: String = text.trim().chars().take(MAX_IMAGE_TEXT_CHARS).collect();
    Ok(if text.is_empty() {
        ImageText::Empty
    } else {
        ImageText::Read(text)
    })
}

/// Languages whose reader takes Latin letters as well as its own, so that it
/// reads a picture in either.
const BOTH_SCRIPTS: [&str; 9] = ["ru", "uk", "be", "bg", "el", "ja", "ko", "zh", "sr-Cyrl"];

/// One reader reads one language. A Latin one turns every other script into
/// noise, so a person who has one of the others gets that one.
fn reader() -> windows_core::Result<OcrEngine> {
    let other = || -> windows_core::Result<Option<OcrEngine>> {
        for tag in GlobalizationPreferences::Languages()? {
            let named = tag.to_string_lossy();
            let both = BOTH_SCRIPTS
                .iter()
                .any(|one| named == *one || named.starts_with(&format!("{one}-")));
            let language = Language::CreateLanguage(&tag)?;
            if both && OcrEngine::IsLanguageSupported(&language)? {
                return OcrEngine::TryCreateFromLanguage(&language).map(Some);
            }
        }
        Ok(None)
    };
    match other() {
        Ok(Some(engine)) => Ok(engine),
        _ => OcrEngine::TryCreateFromUserProfileLanguages(),
    }
}

/// The first of the person's languages, by the name Windows gives it.
fn wanted_language() -> String {
    let named = || -> windows_core::Result<String> {
        let tag = GlobalizationPreferences::Languages()?.GetAt(0)?;
        Ok(Language::CreateLanguage(&tag)?
            .DisplayName()?
            .to_string_lossy())
    };
    named().unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A white 64 by 64 picture, as a BMP file.
    fn blank() -> Vec<u8> {
        let pixels = 64 * 64 * 3usize;
        let mut file = b"BM".to_vec();
        file.extend(((54 + pixels) as u32).to_le_bytes());
        file.extend([0; 4]);
        for value in [54u32, 40, 64, 64] {
            file.extend(value.to_le_bytes());
        }
        file.extend([1, 0, 24, 0]);
        file.extend([0; 24]);
        file.extend(std::iter::repeat_n(255u8, pixels));
        file
    }

    #[test]
    fn what_is_no_picture_is_unreadable_and_a_blank_one_has_no_text() {
        assert!(!matches!(recognize(b"<svg/>"), Ok(ImageText::Read(_))));
        assert!(matches!(
            recognize(&blank()),
            Ok(ImageText::Empty | ImageText::NoLanguage(_))
        ));
        assert_eq!(data_bytes("image/png;base64,aGk="), Some(b"hi".to_vec()));
        assert_eq!(data_bytes("image/svg+xml,<svg/>"), None);
    }

    /// `ZEPHIUM_OCR_PICTURE=<file> cargo test ... -- --ignored --nocapture`
    #[test]
    #[ignore = "reads a picture named by hand"]
    fn reads_a_named_picture() {
        let path = std::env::var("ZEPHIUM_OCR_PICTURE").expect("a picture");
        match recognize(&std::fs::read(path).unwrap()).unwrap() {
            ImageText::Read(text) => println!("{text}"),
            other => println!("{other:?}"),
        }
    }

    #[test]
    fn the_frame_that_loaded_a_resource_is_found() {
        let tree = serde_json::json!({
            "frame": { "id": "top" }, "resources": [],
            "childFrames": [{ "frame": { "id": "in" }, "resources": [{ "url": "https://a/b.png" }] }],
        });
        assert_eq!(frame_of(&tree, "https://a/b.png"), Some("in".into()));
        assert_eq!(frame_of(&tree, "https://a/c.png"), None);
    }
}
