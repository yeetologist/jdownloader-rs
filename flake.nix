{
  description = "JDownloader Rust migration toolchain";
  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/2786a2a72088ecf32aea5b3ec52099e6a7cff78f";
    rust-anything = {
      url = "github:erkamyaman/rust-anything/489969b887e6b9d2fa78944a19869a4f7675db2a";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };
  outputs = { nixpkgs, rust-anything, ... }: {
    devShells = nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" "x86_64-darwin" "aarch64-darwin" ] (system:
      let pkgs = nixpkgs.legacyPackages.${system}; in {
        default = pkgs.mkShell {
          packages = with pkgs; [ cargo rustc clippy rustfmt jdk21_headless python3 rust-anything.packages.${system}.default ];
          JAVA_HOME = "${pkgs.jdk21_headless}";
        };
      });
  };
}
