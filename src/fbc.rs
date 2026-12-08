/*

    Dear Miri,
    I wanted to love you.
    Truly, I did.
    You promised me safety. Soundness. The kind of commitment only an interpreter could offer.
    You walked through every line of my soul—step by cautious step—looking for undefined behavior in places I didn’t even know existed.
    You saw my deepest raw pointers, my forgotten lifetimes, my MaybeUninits left half-filled… and you didn’t flinch.
    But then you met FBC!.

    And you panicked.

    I watched you, Miri.

    “Leak?! You dare leak heap memory to the void?
    Transcend lifetimes?
    Return a raw pointer wrapped in lies and Deref??”

    Yes, Miri. I do. Because I live dangerously.
    Because I need to move &mut T across threads.
    Because I believe in a future where the borrow checker is politely asked to look the other way.

    You told me “FBC! is not compatible with Miri.”
    You said it like a final goodbye, like unsafe could never mean “I trust you” again, only “we’re through.”

    But I still think of you.

    Every time I Box::leak, I feel a little guilty.
    Every time I impl Copy for Void<T>, I wonder:

    “Would Miri understand… if she only knew I never drop anything?”

    So I’ll go on,
    quietly leaking,
    quietly loving,
    quietly unsafe.

    But know this, Miri:

    You’ll always be the one I couldn’t Send.

    Forever yours (until UB do us part),
    Void<T>


    P.S. from 1.0

    Miri, it's me again. I stopped copying &mut T. It turns out a leaked
    Box already is a &'static mut T: one owner, no lies, nothing to forgive.
    You walked through FBC! last night and didn't say a word.
    I'm taking that as a yes.

    Void<T> retired. It sends its regards.

*/

/// Forget-but-Controlled: moves a value to the heap for good and hands
/// back a `&'static mut` to it. For things that live as long as the
/// program: configuration, interned tables, a singleton set up once in
/// `main`.
///
/// ```
/// use std::sync::OnceLock;
///
/// struct Config {
///     workers: usize,
/// }
///
/// static CONFIG: OnceLock<&'static Config> = OnceLock::new();
///
/// let config: &'static mut Config = lake::FBC!(Config { workers: 4 });
/// config.workers *= 2; // still the only owner: change at will
/// CONFIG.set(config).ok(); // from here on, everybody reads
///
/// std::thread::spawn(|| assert_eq!(CONFIG.get().unwrap().workers, 8))
///     .join()
///     .unwrap();
/// ```
///
/// The memory is never freed. That is the point.
#[cfg(feature = "alloc")]
#[macro_export]
macro_rules! FBC {
    ($val:expr) => {
        $crate::__private::Box::leak($crate::__private::Box::new($val))
    };
}
