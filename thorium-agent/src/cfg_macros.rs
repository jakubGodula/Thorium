/// Applies `#[cfg(any(target_os = "freebsd", target_os = "openbsd", target_os = "netbsd", target_os = "dragonfly"))]`
/// to one or more items, avoiding repeated 6-line platform gates across modules.
#[macro_export]
macro_rules! cfg_bsd {
    ($($item:item)*) => {
        $(
            #[cfg(any(
                target_os = "freebsd",
                target_os = "openbsd",
                target_os = "netbsd",
                target_os = "dragonfly"
            ))]
            $item
        )*
    };
}

