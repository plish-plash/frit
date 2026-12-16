# silica-color

Color types with explicit gamma encoding, from the [silica](https://github.com/plish-plash/silica) GUI library, usable on their own.

- `Rgba` is a linear color of four `f32`s, for blending, shading and passing to shaders: it is `bytemuck::Pod`, so a buffer of them uploads as is.
- `Rgba8Gamma` is a gamma-encoded color of four bytes, as images and hex codes are.
- Both **deserialize from whatever a person is likely to write** in a config file: a hex string (`"#rrggbb"` or `"#aarrggbb"`), an integer (`0xAARRGGBB`), or a sequence of three or four bytes (`[r, g, b]` or `[r, g, b, a]`). The bytes are taken as gamma-encoded, and `Rgba` converts them to linear as it deserializes.
- `Rgba` has constants for the common colors (`WHITE`, `BLACK`, `NONE` and others) and small helpers (`with_alpha`, `lerp`, `lighten`, `darken`).
- With the `color` feature, both convert to and from the types of the [`color`](https://docs.rs/color) crate, for other color spaces and CSS syntax.

```rust
use silica_color::{Rgba, Rgba8Gamma};

// Hex codes are gamma-encoded, so parse them as `Rgba8Gamma`, then convert to linear for drawing.
let accent: Rgba8Gamma = "#426074".parse().unwrap();
let linear = Rgba::from(accent);

// Converting back gives the original bytes.
assert_eq!(Rgba8Gamma::from(linear), accent);
```

The crate docs explain when colors should be linear and when gamma-encoded, and what a shader should output for each kind of render target.

License: MIT.
