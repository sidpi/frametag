use std::cell::RefCell;
use std::sync::Arc;

use rune::runtime::{Object, VmError, VmResult};
use rune::{Context, Diagnostics, Module, Source, Sources, Vm};

pub const APPLY_SCRIPT: &str = include_str!("../scripts/apply.rn");

thread_local! {
    static PROGRESS: RefCell<Option<Box<dyn Fn(f64)>>> = const { RefCell::new(None) };
}

fn report_progress(fraction: f64) {
    PROGRESS.with(|slot| {
        if let Some(callback) = slot.borrow().as_ref() {
            callback(fraction);
        }
    });
}

fn put<T: rune::ToValue>(object: &mut Object, name: &str, value: T) {
    let Ok(key) = rune::alloc::String::try_from(name) else {
        return;
    };
    let Ok(value) = rune::to_value(value) else {
        return;
    };
    let _ = object.insert(key, value);
}

#[rune::function]
fn probe(path: String) -> VmResult<Object> {
    match crate::video::probe(std::path::Path::new(&path)) {
        Ok(info) => VmResult::Ok(info_object(&info)),
        Err(message) => VmResult::Err(VmError::panic(message)),
    }
}

#[rune::function]
fn set_tags(path: String, tags: Object) -> VmResult<()> {
    let mut pairs = Vec::new();

    for (key, value) in tags.iter() {
        let Ok(text) = rune::from_value::<String>(value.clone()) else {
            continue;
        };
        pairs.push((key.as_str().to_string(), text));
    }

    match crate::video::set_tags_with_progress(std::path::Path::new(&path), &pairs, report_progress)
    {
        Ok(()) => VmResult::Ok(()),
        Err(message) => VmResult::Err(VmError::panic(message)),
    }
}

fn info_object(info: &crate::video::MediaInfo) -> Object {
    let mut object = Object::new();
    put(&mut object, "path", info.path.clone());
    put(&mut object, "container", info.container.clone());
    put(&mut object, "duration", info.duration);
    put(&mut object, "size_bytes", info.size_bytes);
    put(&mut object, "bitrate", info.bitrate);
    put(&mut object, "video_codec", info.video_codec.clone());
    put(&mut object, "width", info.width);
    put(&mut object, "height", info.height);
    put(&mut object, "audio_codec", info.audio_codec.clone());
    put(&mut object, "title", info.title.clone());
    put(&mut object, "artist", info.artist.clone());
    put(&mut object, "album", info.album.clone());
    put(&mut object, "comment", info.comment.clone());
    put(&mut object, "genre", info.genre.clone());
    put(&mut object, "date", info.date.clone());
    put(&mut object, "stream_count", info.streams.len());
    object
}

fn video_module() -> Result<Module, rune::ContextError> {
    let mut module = Module::with_item(["video"])?;
    module.function_meta(probe)?;
    module.function_meta(set_tags)?;
    Ok(module)
}

pub fn run(
    script: &str,
    path: &str,
    tags: &[(String, String)],
    progress: impl Fn(f64) + Send + 'static,
) -> Result<(), String> {
    PROGRESS.with(|slot| *slot.borrow_mut() = Some(Box::new(progress)));
    let outcome = run_inner(script, path, tags);
    PROGRESS.with(|slot| *slot.borrow_mut() = None);

    match outcome {
        Ok(()) => Ok(()),
        Err(error) => Err(format!("{error:#}")),
    }
}

fn run_inner(
    script: &str,
    path: &str,
    tags: &[(String, String)],
) -> Result<(), rune::support::Error> {
    let mut context = Context::with_default_modules()?;
    context.install(video_module()?)?;

    let runtime = Arc::new(context.runtime()?);
    let mut sources = Sources::new();
    sources.insert(Source::memory(script)?)?;

    let mut diagnostics = Diagnostics::new();
    let result = rune::prepare(&mut sources)
        .with_context(&context)
        .with_diagnostics(&mut diagnostics)
        .build();

    if diagnostics.has_error() {
        let mut buffer = rune::termcolor::Buffer::no_color();
        let _ = diagnostics.emit(&mut buffer, &sources);
        let text = String::from_utf8_lossy(buffer.as_slice()).trim().to_string();
        return Err(rune::support::Error::msg(if text.is_empty() {
            "The Rune script did not compile.".to_string()
        } else {
            text
        }));
    }

    let unit = result?;
    let mut vm = Vm::new(runtime, Arc::new(unit));

    let mut object = Object::new();
    for (key, value) in tags {
        put(&mut object, key, value.clone());
    }

    let argument = rune::to_value(object)?;
    vm.call(["apply"], (path.to_string(), argument))?;
    Ok(())
}
