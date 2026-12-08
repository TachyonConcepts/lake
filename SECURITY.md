# Security

Please report security problems privately through
[the advisory form](https://github.com/TachyonConcepts/lake/security/advisories/new),
not in a public issue. Only the latest release gets fixes.

What counts:

- two allocations that share memory, or one that reaches past the end of
  its lake;
- a pointer handed out that is not aligned for its type;
- a reference into a lake that stays usable after `reset`, `rewind` or the
  end of a `scope`, in code without `unsafe`;
- a `Droplet` whose bytes change because of something allocated after it;
- any other unsound `unsafe`, anything Miri complains about.

What does not: the methods marked `unsafe` (`alloc_unchecked`,
`SmallLake::write_unchecked`) do what they say and nothing more, and break
when their rules are broken. That is their whole point. Destructors of
values in a lake never run, and `FBC!` never frees: both are documented,
and both are leaks, not bugs.

"It is only 30% faster than bumpalo on my machine" is not a security
problem either. Please open a normal issue for that one.
