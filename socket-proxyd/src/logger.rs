pub(crate) fn init() {
    try_init().expect("Failed to initialize logger");
}

pub(crate) fn try_init() -> Result<(), log::SetLoggerError> {
    env_logger::Builder::new()
        .parse_default_env()
        .format_file(false)
        .format_target(false)
        .format_timestamp(None)
        .try_init()
}

pub(crate) fn init_for_test() {
    let _ = try_init();
}
