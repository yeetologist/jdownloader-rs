Decodes `AppWork` HTML character references to UTF-16 units, preserving null input and isolated surrogate references. When `trim` is set, removes leading and trailing units through U+0020 after decoding.

# Errors

Returns `InvalidCodePoint` for numeric references above U+10FFFF that fit in a Java signed integer. Numbers outside that integer range remain literal, as do unknown names. Parsed nonpositive numbers are discarded.
