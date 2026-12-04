use crate::error::CoreError;

/// UI 종료와 분리된 Core 종료를 기다린다.
///
/// Unix에서는 Ctrl+C(SIGINT)와 SIGTERM, Windows에서는 Ctrl+C를 정상 종료로 처리한다.
pub fn wait_for_shutdown() -> Result<(), CoreError> {
    #[cfg(unix)]
    {
        use signal_hook::consts::signal::{SIGINT, SIGTERM};
        use signal_hook::iterator::Signals;

        let mut signals = Signals::new([SIGINT, SIGTERM]).map_err(|error| CoreError::Shutdown {
            message: error.to_string(),
        })?;
        let _signal = signals.forever().next();
        Ok(())
    }

    #[cfg(windows)]
    {
        let (sender, receiver) = std::sync::mpsc::sync_channel(1);
        ctrlc::set_handler(move || {
            let _ = sender.try_send(());
        })
        .map_err(|error| CoreError::Shutdown {
            message: error.to_string(),
        })?;

        let _ = receiver.recv();
        Ok(())
    }
}
