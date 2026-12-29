# Foxy Viewer RS: licencias

Foxy Viewer RS se distribuye bajo **GPL-3.0-or-later** (archivo `LICENSE`), igual que el Foxy Viewer original en C++/Qt. El código fuente está en <https://github.com/VuloB1/ProjectFoxy-rs>.

Los textos completos de las licencias de terceros van en `THIRD_PARTY_NOTICES.txt`, que `tools/pack-windows.ps1` genera junto al ejecutable.

Este documento es un resumen técnico basado en lo que declaran vcpkg y cada crate. No es asesoría legal.

## Bibliotecas nativas

Se compilan con vcpkg (triplet `x64-windows`, `builtin-baseline` fijado en `vcpkg.json`) y se cargan como DLL independientes, de modo que cualquiera puede reemplazarlas. Su código fuente y sus recetas de compilación están en <https://github.com/microsoft/vcpkg/tree/10541e317a660f4165ba4ac2851ab54a8d4577b1/ports>.

| Componente | Versión | Licencia | Uso |
|---|---|---|---|
| libvips | 8.18.5 | LGPL-2.1-or-later | Abrir JPEG, PNG, WebP y TIFF |
| LibRaw (`raw_r`) | 0.22.2 | (LGPL-2.1-only OR CDDL-1.0) AND BSD-3-Clause | RAW de cámara. Se usa bajo LGPL-2.1 |
| libheif | 1.23.5 | LGPL-3.0-only AND MIT | HEIC, HEIF y AVIF |
| libde265 | 1.1.3 | LGPL-3.0-only | Decodificador HEVC de libheif |
| libaom | 3.15.1 | BSD-2-Clause AND BSD-3-Clause AND MIT AND ISC | AV1 para AVIF |
| exiv2 | 0.28.8 | GPL-2.0-or-later | Leer metadatos y conservarlos al guardar |
| GLib, GObject | 2.90.0 | LGPL-2.1-or-later AND (LGPL-2.1-only OR MPL-1.1) | Base de libvips |
| gettext-libintl, libiconv | 0.22.5, 1.19 | LGPL-2.1-or-later | Dependencias de GLib |
| libffi, PCRE2, Expat | 3.8.0, 10.47, 2.8.5 | MIT, BSD-3-Clause, MIT AND CC0-1.0 | Dependencias de GLib, libvips y exiv2 |
| Little CMS | 2.19.1 | MIT | Gestión de color. El perfil sRGB incrustado al guardar se generó con ella |
| libjpeg-turbo | 3.2.0 | BSD-3-Clause AND IJG | JPEG |
| libpng, libspng, libwebp, libtiff | 1.6.58, 0.7.4, 1.6.0, 4.7.2 | libpng-2.0, BSD-2-Clause AND libpng-2.0, BSD-3-Clause, libtiff | Formatos de imagen |
| JasPer | 4.2.9 | JasPer-2.0 | Dependencia de LibRaw |
| zlib, liblzma, inih | 1.3.2, 5.8.4, 62 | Zlib, 0BSD, BSD-3-Clause | Compresión y configuración |

El paquete incluye también el runtime de Visual C++ (`vcruntime140`, `msvcp140`), redistribuible según las condiciones de Visual Studio.

### x265

`vcpkg.json` pide libheif con `"default-features": false`. Sin eso, libheif arrastra x265, un codificador HEVC que el programa no usa. HEIC se sigue abriendo con libde265, y el script de empaquetado se detiene si `libx265.dll` aparece en la carpeta.

### Patentes

La licencia del código de libde265 no concede por sí sola derechos sobre las patentes de HEVC/H.265 en todos los países.

## Bibliotecas de Rust

Van enlazadas dentro de `ProjectFoxy.exe`. La interfaz usa GPUI (Apache-2.0). El resto, entre ellas `image`, `moxcms`, `rayon`, `zip`, `gif`, `png`, `jpeg-encoder`, `kamadak-exif`, `rfd`, `arboard` y `windows`, usa licencias permisivas: MIT, Apache-2.0, BSD, Zlib, ISC, BSL-1.0, Unicode-3.0 e IJG. La lista completa, con versiones y textos, está en `THIRD_PARTY_NOTICES.txt`.

El reconocimiento de texto, la lectura de PDF y la de vídeo usan componentes del propio Windows. Si `ffmpeg` está instalado, el programa puede recurrir a él para vídeos que Windows no abre, pero no lo distribuye.

## Base de datos de lentes (Lensfun)

`assets/lensfun` contiene los perfiles de cámaras y objetivos del proyecto [Lensfun](https://lensfun.github.io/), sin modificar. Solo se usan los datos: el programa los lee con código propio y no incluye la biblioteca Lensfun.

Los datos están bajo [CC BY-SA 3.0](https://creativecommons.org/licenses/by-sa/3.0/). Hay que dar crédito a los colaboradores de Lensfun y enlazar la licencia. Quien los redistribuya modificados debe publicar esos cambios con la misma licencia.

## Al cambiar dependencias

- Mantén las bibliotecas LGPL como DLL.
- Si cambias el `builtin-baseline` o añades una dependencia, revisa las versiones y licencias de esta página.
- Genera cada versión con `tools/pack-windows.ps1` para que los avisos correspondan a lo que se distribuye.
