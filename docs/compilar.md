# Compilar y publicar

Hace falta [Rust](https://rustup.rs) estable.

```
cargo build --release
```

El resultado es `target\release\LightDesktop.exe`. En Linux el mismo comando genera una vista previa con datos de ejemplo, útil para trabajar en la interfaz sin Windows a mano.

```
cargo test
```

## CI y versiones

- **Cada push a `main`** ([`ci.yml`](../.github/workflows/ci.yml)) compila el `.exe` en Windows, pasa los tests y lo prueba en cinco máquinas a la vez: arranca la aplicación, habla con su servidor MCP, simula un hook y guarda capturas de pantalla. El `.exe` queda en la prerelease `ci-latest` (y como artefacto de la ejecución), y el informe con las capturas en la rama `ci-results`. Cualquier otra rama se puede probar igual lanzando el flujo a mano (*Actions › CI › Run workflow*): su `.exe` va a la prerelease `ci-dev` y su informe a la rama `ci-results-dev`.
- **Si todo pasa, ese mismo push a `main` publica una versión.** Con `version = "0.2.0"` en `Cargo.toml`, la ejecución número 57 de la CI compila y publica `v0.2.57`, con `LightDesktop.exe` y su suma SHA-256. No hay que etiquetar nada: el histórico de versiones es la pestaña Releases, y de ahí se [actualizan solos](../README.md#actualizaciones) los LightDesktop instalados. Si alguna prueba falla, no se publica y nadie se actualiza a esa compilación.
- **Para cambiar de serie** (de `0.2.x` a `0.3.x`), sube `version` en `Cargo.toml` a `0.3.0`: la siguiente será `v0.3.58`.
- **Las etiquetas `vX.Y.Z` puestas a mano** ([`release.yml`](../.github/workflows/release.yml)) siguen funcionando, y sirven sobre todo para versiones previas (`v0.2.0-beta.1`), que no se ofrecen como actualización.
