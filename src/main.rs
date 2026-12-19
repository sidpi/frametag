#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod app;
mod rune_host;
mod updater;
mod video;

use app::TitleChanger;
use glassloom::gpui::{
    App, AppContext, Application, Bounds, WindowBounds, WindowOptions, point, px, size,
};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();

    if !args.is_empty() {
        if let Err(message) = run_command(&args) {
            eprintln!("{message}");
            std::process::exit(1);
        }
        return;
    }

    run_gui();
}

fn run_gui() {
    let application = Application::new();

    application.run(|cx: &mut App| {
        let bounds = Bounds::new(point(px(32.), px(40.)), size(px(960.), px(600.)));

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                ..Default::default()
            },
            |window, cx| {
                window.set_window_title("FrameTag");
                cx.new(|cx| TitleChanger::new(window, cx))
            },
        )
        .unwrap();

        cx.activate(true);
    });
}

fn run_command(args: &[String]) -> Result<(), String> {
    match args[0].as_str() {
        "install" => {
            video::install_ffmpeg()?;
            println!("FFmpeg installed.");
            Ok(())
        }
        "check-update" => {
            println!("current: {}", updater::CURRENT_TAG);
            match updater::check_latest()? {
                Some(update) => println!("Update available: {}", update.tag),
                None => println!("Up to date ({})", updater::CURRENT_TAG),
            }
            Ok(())
        }
        "probe" => {
            let path = args
                .get(1)
                .ok_or("usage: title-changer probe <file>".to_string())?;
            let info = video::probe(std::path::Path::new(path))?;
            println!("format: {}", info.container);
            println!("duration: {}", video::format_duration(info.duration));
            println!("size: {}", video::format_size(info.size_bytes));
            println!("title: {}", info.title);
            println!("artist: {}", info.artist);
            println!("album: {}", info.album);
            println!("comment: {}", info.comment);
            println!("genre: {}", info.genre);
            println!("date: {}", info.date);
            for stream in &info.streams {
                println!("stream: {} {} {}", stream.kind, stream.codec, stream.detail);
            }
            Ok(())
        }
        "set" => {
            let path = args
                .get(1)
                .ok_or("usage: title-changer set <file> key=value ...".to_string())?;
            let tags: Vec<(String, String)> = args[2..]
                .iter()
                .filter_map(|pair| pair.split_once('='))
                .map(|(key, value)| (key.to_string(), value.to_string()))
                .collect();
            let outcome = rune_host::run(rune_host::APPLY_SCRIPT, path, &tags, |fraction| {
                eprint!("\r{:.0}%", fraction * 100.0);
            });
            eprintln!();
            outcome
        }
        other => Err(format!("unknown command: {other}")),
    }
}
