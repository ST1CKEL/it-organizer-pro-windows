//! Desktop appearance independent of the app's explicit light/dark preference.
use eframe::egui;

#[derive(Default)]
pub(super) struct SystemAppearance {
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    value: std::sync::Arc<std::sync::atomic::AtomicU8>,
    #[cfg(target_os = "linux")]
    stop: Option<async_channel::Sender<()>>,
    #[cfg(target_os = "windows")]
    stop: Option<std::sync::mpsc::Sender<()>>,
    #[cfg(any(target_os = "linux", target_os = "windows"))]
    thread: Option<std::thread::JoinHandle<()>>,
}
impl SystemAppearance {
    pub fn start(ctx: egui::Context) -> Self {
        #[cfg(target_os = "linux")]
        {
            let value = std::sync::Arc::default();
            let (stop, stopped) = async_channel::bounded::<()>(1);
            let observed = std::sync::Arc::clone(&value);
            let thread = std::thread::Builder::new()
                .name("system-appearance".into())
                .spawn(move || {
                    async_io::block_on(futures_lite::future::race(
                        linux::follow(observed, ctx),
                        async {
                            let _ = stopped.recv().await;
                        },
                    ));
                })
                .ok();
            Self {
                value,
                stop: Some(stop),
                thread,
            }
        }
        #[cfg(target_os = "windows")]
        {
            let value = std::sync::Arc::default();
            let (stop, stopped) = std::sync::mpsc::channel();
            let observed = std::sync::Arc::clone(&value);
            let thread = std::thread::Builder::new()
                .name("system-appearance".into())
                .spawn(move || windows_appearance::follow(observed, ctx, stopped))
                .ok();
            Self {
                value,
                stop: Some(stop),
                thread,
            }
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            let _ = ctx;
            Self::default()
        }
    }
    pub fn current(&self) -> Option<egui::Theme> {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        {
            return decode(self.value.load(std::sync::atomic::Ordering::Acquire));
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            None
        }
    }
}
#[cfg(any(target_os = "linux", target_os = "windows", test))]
fn decode(value: u8) -> Option<egui::Theme> {
    match value {
        1 => Some(egui::Theme::Dark),
        2 => Some(egui::Theme::Light),
        _ => None,
    }
}
impl Drop for SystemAppearance {
    fn drop(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if let Some(stop) = self.stop.take() {
                let _ = stop.try_send(());
            }
        }
        #[cfg(target_os = "windows")]
        if let Some(stop) = self.stop.take() {
            let _ = stop.send(());
        }
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}
#[cfg(any(target_os = "windows", test))]
fn foreground_theme(red: u8, green: u8, blue: u8) -> egui::Theme {
    // Microsoft's Win32 guidance: light foreground means a dark app mode.
    if 2 * u32::from(red) + 5 * u32::from(green) + u32::from(blue) > 8 * 128 {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    }
}
#[cfg(target_os = "windows")]
mod windows_appearance {
    use super::*;
    use std::{
        sync::{
            Arc,
            atomic::{AtomicU8, Ordering},
            mpsc::{Receiver, RecvTimeoutError},
        },
        time::Duration,
    };
    use windows::{
        UI::ViewManagement::{UIColorType, UISettings},
        Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    };

    pub fn follow(value: Arc<AtomicU8>, ctx: egui::Context, stopped: Receiver<()>) {
        // Use the documented UISettings API rather than winit's undocumented
        // UxTheme detection, which can stay light after an actual Windows change.
        if unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_err() {
            return;
        }
        let mut settings = None;
        loop {
            if settings.is_none() {
                settings = UISettings::new().ok();
            }
            let theme = settings
                .as_ref()
                .and_then(|s| s.GetColorValue(UIColorType::Foreground).ok())
                .map(|c| foreground_theme(c.R, c.G, c.B));
            if theme.is_none() {
                settings = None;
            }
            let next = match theme {
                Some(egui::Theme::Dark) => 1,
                Some(egui::Theme::Light) => 2,
                None => 0,
            };
            if value.swap(next, Ordering::AcqRel) != next {
                ctx.request_repaint();
            }
            // A bounded read cadence also recovers if the settings provider was
            // temporarily unavailable. Closing the app wakes this immediately.
            match stopped.recv_timeout(Duration::from_millis(500)) {
                Err(RecvTimeoutError::Timeout) => (),
                _ => break,
            }
        }
        drop(settings);
        unsafe {
            RoUninitialize();
        }
    }
}
#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use ashpd::desktop::settings::{ColorScheme, Settings};
    use futures_lite::{StreamExt, future};
    use std::{
        future::Future,
        sync::{
            Arc,
            atomic::{AtomicU8, Ordering},
        },
        time::Duration,
    };
    async fn bounded<T>(operation: impl Future<Output = Result<T, ashpd::Error>>) -> Result<T, ()> {
        future::race(async { operation.await.map_err(|_| ()) }, async {
            async_io::Timer::after(Duration::from_secs(2)).await;
            Err(())
        })
        .await
    }
    fn publish(value: &AtomicU8, ctx: &egui::Context, scheme: ColorScheme) {
        let next = match scheme {
            ColorScheme::PreferDark => 1,
            ColorScheme::PreferLight => 2,
            _ => 0,
        };
        if value.swap(next, Ordering::AcqRel) != next {
            ctx.request_repaint();
        }
    }
    async fn watch(value: &AtomicU8, ctx: &egui::Context) -> Result<(), ()> {
        let settings = bounded(Settings::new()).await?;
        // Subscribe before reading, so a change during startup is not lost.
        let mut changes = bounded(settings.receive_color_scheme_changed()).await?;
        publish(value, ctx, bounded(settings.color_scheme()).await?);
        enum Update {
            Change(Option<ColorScheme>),
            Refresh,
        }
        loop {
            // Periodic reads also recover after a portal service replacement or
            // a missed signal. Neither portal setup nor reads block the UI.
            match future::race(async { Update::Change(changes.next().await) }, async {
                async_io::Timer::after(Duration::from_secs(10)).await;
                Update::Refresh
            })
            .await
            {
                Update::Change(Some(scheme)) => publish(value, ctx, scheme),
                Update::Change(None) => return Err(()),
                Update::Refresh => publish(value, ctx, bounded(settings.color_scheme()).await?),
            }
        }
    }
    pub async fn follow(value: Arc<AtomicU8>, ctx: egui::Context) {
        loop {
            let _ = watch(&value, &ctx).await;
            publish(&value, &ctx, ColorScheme::NoPreference);
            async_io::Timer::after(Duration::from_secs(5)).await;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn standard_color_scheme_values_keep_unknown_as_no_preference() {
        assert_eq!(decode(1), Some(egui::Theme::Dark));
        assert_eq!(decode(2), Some(egui::Theme::Light));
        for value in [0, 3, 255] {
            assert_eq!(decode(value), None);
        }
    }
    #[test]
    fn windows_foreground_brightness_selects_the_opposite_surface() {
        assert_eq!(foreground_theme(0, 0, 0), egui::Theme::Light);
        assert_eq!(foreground_theme(255, 255, 255), egui::Theme::Dark);
        assert_eq!(foreground_theme(128, 128, 128), egui::Theme::Light);
        assert_eq!(foreground_theme(129, 129, 129), egui::Theme::Dark);
        assert_eq!(foreground_theme(180, 220, 240), egui::Theme::Dark);
    }
}
