# Separate built-in and independently updated plugins

Native Rust built-ins and sandboxed WebAssembly plugins share interfaces, avoiding an unstable native plugin ABI while supporting independent updates. Track all upstream plugin families, including obsolete and unverified implementations; do not silently narrow support.
