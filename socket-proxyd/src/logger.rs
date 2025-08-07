pub fn init() {
    try_init("info").expect("Failed to initialize logger");
}

pub(crate) fn try_init(
    default_filter: &'static str,
) -> Result<(), log::SetLoggerError> {
    let env = env_logger::Env::default().default_filter_or(default_filter);
    env_logger::Builder::from_env(env)
        .format_file(false)
        .format_target(false)
        .format_timestamp(None)
        .try_init()
}

#[cfg(test)]
pub(crate) fn init_for_test() {
    let _ = try_init("off");
}
