//! Work on many values at once.

/// Writes a function that works on eight values at once where the processor
/// can (AVX2: every PC of the last ten years), and as it is elsewhere.
macro_rules! wide {
    (
        $(#[$about:meta])*
        $seen:vis fn $name:ident $(<const $n:ident: usize>)? (
            $($a:ident: $t:ty),* $(,)?
        ) $(-> $r:ty)? $body:block
    ) => {
        $(#[$about])*
        #[allow(clippy::too_many_arguments)]
        $seen fn $name $(<const $n: usize>)? ($($a: $t),*) $(-> $r)? {
            #[allow(clippy::too_many_arguments)]
            #[inline(always)]
            fn plain $(<const $n: usize>)? ($($a: $t),*) $(-> $r)? $body

            #[cfg(target_arch = "x86_64")]
            {
                #[allow(clippy::too_many_arguments)]
                #[target_feature(enable = "avx2")]
                fn eight $(<const $n: usize>)? ($($a: $t),*) $(-> $r)? {
                    plain $(::<$n>)? ($($a),*)
                }
                if std::arch::is_x86_feature_detected!("avx2") {
                    // SAFETY: the processor was asked just now.
                    return unsafe { eight $(::<$n>)? ($($a),*) };
                }
            }
            plain $(::<$n>)? ($($a),*)
        }
    };
}

pub(crate) use wide;
