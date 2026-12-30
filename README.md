# Foxy Viewer (Rust + GPUI)

Reescritura nativa de [Foxy Viewer](https://github.com/VuloB1/ProjectFoxy) en Rust, con interfaz GPUI.

El original en C++/Qt queda como referencia. Este repo busca la misma interfaz y las mismas funciones, con menos copias de píxeles y un arranque más liviano.

## Compilar

Requisitos: Rust estable, MSVC (Windows) y, para HEIC/RAW/metadatos completos, las librerías de `vcpkg.json`.

```powershell
$env:VCPKG_ROOT = "C:\vcpkg"
vcpkg install --triplet x64-windows
cargo run -p foxy-app -- foto.jpg
```

Sin las librerías nativas el visor abre JPEG, PNG, WebP, TIFF, BMP, GIF e ICO. HEIC, AVIF y RAW de cámara necesitan libheif y LibRaw. Las librerías se buscan primero junto al ejecutable y después en `vcpkg_installed`. exiv2 entra por `native/exiv2_c.cpp` (`foxy_meta.dll`); si no está, los metadatos JPEG salen de EXIF embebido.

Esta versión es solo para Windows.

Para el zip portable y, si Inno Setup está instalado, el instalador:

```powershell
.\tools\pack-windows.ps1 -Version 0.1.2
```

El instalador se llama **Foxy Viewer RS** y convive con el original: tiene su propia carpeta, identificador y entrada de inicio automático. En el primer arranque copia las preferencias del original sin modificarlas.

Para publicar una actualización, crea en GitHub una release con etiqueta `vX.Y.Z` y adjunta `ProjectFoxy-Setup-X.Y.Z.exe` y `SHA256SUMS.txt`.

## Estructura

- `crates/foxy-core`: decode, carpeta, miniaturas, edición, guardado. Sin UI.
- `crates/foxy-app`: ventana GPUI.
- `i18n/strings.tsv`: los mismos textos que el original, en seis idiomas.
- `reference/ProjectFoxy`: clon de solo lectura del original (no se versiona).

## Licencia

GPL-3.0-or-later, igual que el original.
