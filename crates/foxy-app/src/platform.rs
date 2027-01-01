use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;

static TRAY_OPEN: AtomicBool = AtomicBool::new(false);
static TRAY_QUIT: AtomicBool = AtomicBool::new(false);
static TRAY_VISIBLE: AtomicBool = AtomicBool::new(false);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);
static TRAY_STARTED: OnceLock<()> = OnceLock::new();
static DIALOG_BUSY: AtomicBool = AtomicBool::new(false);

pub const VERSION: &str = match option_env!("FOXY_VERSION") {
    Some(v) => v,
    None => env!("CARGO_PKG_VERSION"),
};

static HANDED: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

fn quiet(program: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new(program);
    cmd.creation_flags(0x0800_0000);
    cmd
}

fn handoff_file() -> PathBuf {
    std::env::temp_dir().join("ProjectFoxyRs-open.txt")
}

/// Gives `path` to the instance that is already running and brings it forward.
pub fn hand_over(path: Option<&Path>) {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, FindWindowExW, PostMessageW};
    let text = path.and_then(|p| std::path::absolute(p).ok()).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let _ = std::fs::write(handoff_file(), text);
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
        if let Ok(hwnd) = FindWindowExW(None, None, w!("ProjectFoxyRsTray"), None) {
            let _ = PostMessageW(hwnd, 0x8003, WPARAM(0), LPARAM(0));
        }
    }
}

pub fn take_handed() -> Option<PathBuf> {
    HANDED.lock().ok()?.take()
}

pub enum TrayEvent {
    Open,
    Quit,
}

static TRAY_LABELS: std::sync::Mutex<[String; 2]> = std::sync::Mutex::new([String::new(), String::new()]);

pub fn set_tray_labels(open: String, quit: String) {
    if let Ok(mut labels) = TRAY_LABELS.lock() {
        *labels = [open, quit];
    }
}

pub fn set_tray_visible(on: bool) {
    TRAY_VISIBLE.store(on, Ordering::SeqCst);
    TRAY_STARTED.get_or_init(|| {
        std::thread::spawn(tray_loop);
    });
    let hwnd = TRAY_HWND.load(Ordering::SeqCst);
    if hwnd != 0 {
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                windows::Win32::Foundation::HWND(hwnd as *mut _),
                0x8002,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            )
            .ok();
        }
    }
}

pub fn set_dialog_busy(on: bool) {
    DIALOG_BUSY.store(on, Ordering::SeqCst);
}

pub fn dialog_busy() -> bool {
    DIALOG_BUSY.load(Ordering::SeqCst)
}

pub fn take_tray_event() -> Option<TrayEvent> {
    if TRAY_QUIT.swap(false, Ordering::SeqCst) {
        Some(TrayEvent::Quit)
    } else if TRAY_OPEN.swap(false, Ordering::SeqCst) {
        Some(TrayEvent::Open)
    } else {
        None
    }
}

pub fn hide_main_window() {
    show_or_hide_main(false);
}

pub fn trim_memory() {
    use windows::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe {
        let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX);
    }
}

pub fn show_main_window() {
    show_or_hide_main(true);
}

fn show_or_hide_main(show: bool) {
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_HIDE, SW_RESTORE, SW_SHOW};
    unsafe {
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetWindowThreadProcessId, IsIconic};
        let mut found = None;
        while let Ok(hwnd) = FindWindowExW(None, found.unwrap_or_default(), w!("Zed::Window"), w!("Foxy Viewer")) {
            found = Some(hwnd);
            let mut pid = 0;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid != std::process::id() {
                continue;
            }
            if show {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = ShowWindow(hwnd, SW_SHOW);
                let _ = SetForegroundWindow(hwnd);
            } else {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
            break;
        }
    }
}

pub fn set_autostart(enabled: bool) -> Result<(), String> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ};
    unsafe {
        let mut key = Default::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), 0, KEY_SET_VALUE, &mut key) != windows::Win32::Foundation::WIN32_ERROR(0) {
            return Err("No se pudo guardar el inicio con Windows".into());
        }
        let result = if enabled {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let command = format!("\"{}\" --background", exe.display());
            let wide: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
            if RegSetValueExW(key, w!("ProjectFoxyRs"), 0, REG_SZ, Some(bytes)) == windows::Win32::Foundation::WIN32_ERROR(0) {
                Ok(())
            } else {
                Err("No se pudo guardar el inicio con Windows".into())
            }
        } else {
            let _ = RegDeleteValueW(key, w!("ProjectFoxyRs"));
            Ok(())
        };
        let _ = RegCloseKey(key);
        result
    }
}

pub fn recycle(path: &Path) -> Result<(), String> {
    recycle_windows(path)
}

pub fn goes_to_trash(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let root = path.ancestors().last().unwrap_or(path);
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    unsafe { GetDriveTypeW(windows::core::PCWSTR(wide.as_ptr())) == 3 }
}

pub fn set_wallpaper(path: &Path) -> Result<(), String> {
    wallpaper_windows(path)
}

pub fn copy_image_to_clipboard(pixels: &foxy_core::Pixels) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard
        .set_image(arboard::ImageData {
            width: pixels.width as usize,
            height: pixels.height as usize,
            bytes: std::borrow::Cow::Borrowed(&pixels.rgba),
        })
        .map_err(|e| e.to_string())
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text.to_string()).map_err(|e| e.to_string())
}

pub fn paste_image_from_clipboard() -> Result<foxy_core::Pixels, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    let image = clipboard.get_image().map_err(|e| e.to_string())?;
    Ok(foxy_core::Pixels::new(
        image.width as u32,
        image.height as u32,
        image.bytes.into_owned(),
    ))
}

pub fn claim_single_instance() -> bool {
    single_instance_windows()
}

#[derive(Clone, Debug)]
pub struct OcrWord {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub fn recognize_words(path: &Path) -> Result<Vec<OcrWord>, String> {
    ocr_windows(path)
}

pub fn is_newer(version: &str, than: &str) -> bool {
    let parse = |v: &str| v.split('.').map(|n| n.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
    parse(version) > parse(than)
}

#[derive(Clone, Debug)]
pub struct UpdateRelease {
    pub version: String,
    pub installer_url: String,
    pub sums_url: String,
}

pub fn fetch_release() -> Option<UpdateRelease> {
    let body = ureq_get("https://api.github.com/repos/VuloB1/ProjectFoxy-rs/releases/latest")?;
    parse_release(&body)
}

fn parse_release(body: &str) -> Option<UpdateRelease> {
    let tag = body.split("\"tag_name\"").nth(1)?;
    let tag = tag.split('"').nth(1)?;
    let version = tag.trim_start_matches('v').to_string();
    let mut installer_url = String::new();
    let mut sums_url = String::new();
    for chunk in body.split("\"browser_download_url\"") {
        let Some(url) = chunk.split('"').nth(1) else { continue };
        if !url.starts_with("https://github.com/VuloB1/ProjectFoxy-rs/releases/download/") {
            continue;
        }
        if url.contains("ProjectFoxy-Setup-") && url.ends_with(".exe") {
            installer_url = url.to_string();
        } else if url.ends_with("SHA256SUMS.txt") {
            sums_url = url.to_string();
        }
    }
    Some(UpdateRelease { version, installer_url, sums_url })
}

pub fn download_setup(release: &UpdateRelease, progress: &std::sync::atomic::AtomicU32) -> Result<PathBuf, String> {
    if release.installer_url.is_empty() || release.sums_url.is_empty() {
        return Err("La versión no trae su suma de verificación, así que no se instala desde aquí.".into());
    }
    let dir = std::env::temp_dir().join("ProjectFoxyRs-update");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = release.installer_url.rsplit('/').next().unwrap_or("ProjectFoxy-Setup.exe");
    let setup = dir.join(name);
    let sums = dir.join("SHA256SUMS.txt");
    curl_download(&release.installer_url, &setup, Some(progress))?;
    progress.store(920, std::sync::atomic::Ordering::Relaxed);
    curl_download(&release.sums_url, &sums, None)?;
    progress.store(1000, std::sync::atomic::Ordering::Relaxed);
    let expected = expected_sum(&std::fs::read_to_string(&sums).map_err(|e| e.to_string())?, name)
        .ok_or_else(|| "La versión no trae su suma de verificación, así que no se instala desde aquí.".to_string())?;
    let actual = file_sha256(&setup)?;
    if !actual.eq_ignore_ascii_case(&expected) {
        let _ = std::fs::remove_file(&setup);
        return Err("La descarga llegó dañada y se ha descartado.".into());
    }
    Ok(setup)
}

fn curl_download(url: &str, dest: &Path, progress: Option<&std::sync::atomic::AtomicU32>) -> Result<(), String> {
    let total = content_length(url);
    let mut child = quiet("curl")
        .args(["-fsSL", "-A", "ProjectFoxy", "-o"])
        .arg(dest)
        .arg(url)
        .spawn()
        .map_err(|e| e.to_string())?;
    loop {
        if let Some(progress) = progress
            && let (Some(total), Ok(meta)) = (total, std::fs::metadata(dest))
            && total > 0
        {
            progress.store(((meta.len().saturating_mul(900) / total).min(900)) as u32, std::sync::atomic::Ordering::Relaxed);
        }
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(_)) => return Err("No se pudo descargar. Revisa tu conexión e inténtalo de nuevo.".into()),
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(120)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn content_length(url: &str) -> Option<u64> {
    let output = quiet("curl").args(["-fsSLI", "-A", "ProjectFoxy", url]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8_lossy(&output.stdout).lines().rev().find_map(|line| {
        let (name, value) = line.split_once(':')?;
        name.eq_ignore_ascii_case("content-length").then(|| value.trim().parse().ok()).flatten()
    })
}

fn expected_sum(sums: &str, name: &str) -> Option<String> {
    for line in sums.lines() {
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(file)) = (parts.next(), parts.next()) else { continue };
        let file = file.trim_start_matches('*');
        if file.ends_with(name) {
            return Some(hash.to_string());
        }
    }
    None
}

fn file_sha256(path: &Path) -> Result<String, String> {
    let output = quiet("powershell")
        .args(["-NoProfile", "-Command", &format!("(Get-FileHash -Algorithm SHA256 -LiteralPath '{}').Hash", path.display().to_string().replace('\'', "''"))])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

fn ureq_get(url: &str) -> Option<String> {
    let output = quiet("curl")
        .args(["-fsSL", "--max-time", "15", "-A", "ProjectFoxy", url])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

pub fn render_pdf_pages(path: &Path, cache: &Path) -> Result<Vec<PathBuf>, String> {
    pdf_windows(path, cache)
}

fn recycle_windows(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, FO_DELETE};
    let mut from: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).chain(std::iter::once(0)).collect();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: windows::core::PCWSTR(from.as_mut_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_WANTNUKEWARNING).0 as u16,
        ..Default::default()
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 || op.fAnyOperationsAborted.as_bool() {
        Err("No se pudo enviar a la papelera".into())
    } else {
        Ok(())
    }
}

fn wallpaper_windows(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPI_SETDESKWALLPAPER, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE};
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok.is_ok() {
        Ok(())
    } else {
        Err("No se pudo cambiar el fondo de escritorio".into())
    }
}

fn single_instance_windows() -> bool {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows::Win32::System::Threading::CreateMutexW;
    unsafe {
        let handle = CreateMutexW(None, true, w!("ProjectFoxyRsSingleInstance"));
        if handle.is_err() {
            return true;
        }
        GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// WinRT rejects relative paths and `..` segments.
fn script_path(path: &Path) -> String {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()).display().to_string().replace('\'', "''")
}

fn ocr_windows(path: &Path) -> Result<Vec<OcrWord>, String> {
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$inv = [Globalization.CultureInfo]::InvariantCulture
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
$null = [Windows.Media.Ocr.OcrEngine,Windows.Foundation,ContentType=WindowsRuntime]
$null = [Windows.Graphics.Imaging.BitmapDecoder,Windows.Graphics,ContentType=WindowsRuntime]
function Await($WinRtTask, $ResultType) {{
  $asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }} | Select-Object -First 1
  $netTask = $asTask.MakeGenericMethod($ResultType).Invoke($null, @($WinRtTask))
  $netTask.Wait(-1) | Out-Null
  $netTask.Result
}}
$file = Await ([Windows.Storage.StorageFile]::GetFileFromPathAsync('{}')) ([Windows.Storage.StorageFile])
$stream = Await ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])
$decoder = Await ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])
$bitmap = Await ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])
$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()
if ($null -eq $engine) {{ exit 3 }}
$result = Await ($engine.RecognizeAsync($bitmap)) ([Windows.Media.Ocr.OcrResult])
foreach ($line in $result.Lines) {{
  foreach ($word in $line.Words) {{
    $r = $word.BoundingRect
    Write-Output ([string]::Join([string][char]9, [string[]]@($word.Text, $r.X.ToString($inv), $r.Y.ToString($inv), $r.Width.ToString($inv), $r.Height.ToString($inv))))
  }}
}}
"#,
        script_path(path)
    );
    let output = quiet("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| e.to_string())?;
    if output.status.code() == Some(3) {
        return Err("Windows no tiene instalado un idioma para reconocer texto".into());
    }
    if !output.status.success() {
        return Err("No se pudo reconocer el texto de la imagen.".into());
    }
    Ok(parse_ocr_words(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_ocr_words(text: &str) -> Vec<OcrWord> {
    text.trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            let text = parts.next()?.trim();
            if text.is_empty() {
                return None;
            }
            Some(OcrWord {
                text: text.to_string(),
                x: parts.next()?.trim().parse().ok()?,
                y: parts.next()?.trim().parse().ok()?,
                w: parts.next()?.trim().parse().ok()?,
                h: parts.next()?.trim().parse().ok()?,
            })
        })
        .collect()
}

fn pdf_windows(path: &Path, cache: &Path) -> Result<Vec<PathBuf>, String> {
    std::fs::create_dir_all(cache).map_err(|e| e.to_string())?;
    let script = format!(
        r#"$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Runtime.WindowsRuntime
$null = [Windows.Storage.StorageFile,Windows.Storage,ContentType=WindowsRuntime]
$null = [Windows.Data.Pdf.PdfDocument,Windows.Data.Pdf,ContentType=WindowsRuntime]
function AwaitOp($WinRtTask, $ResultType) {{
  $asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' }} | Select-Object -First 1
  $netTask = $asTask.MakeGenericMethod($ResultType).Invoke($null, @($WinRtTask))
  $netTask.Wait(-1) | Out-Null
  $netTask.Result
}}
function AwaitAct($WinRtTask) {{
  $asTask = [System.WindowsRuntimeSystemExtensions].GetMethods() | Where-Object {{ $_.Name -eq 'AsTask' -and $_.GetParameters().Count -eq 1 -and $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncAction' }} | Select-Object -First 1
  $netTask = $asTask.Invoke($null, @($WinRtTask))
  $netTask.Wait(-1) | Out-Null
}}
$file = AwaitOp ([Windows.Storage.StorageFile]::GetFileFromPathAsync('{src}')) ([Windows.Storage.StorageFile])
$doc = AwaitOp ([Windows.Data.Pdf.PdfDocument]::LoadFromFileAsync($file)) ([Windows.Data.Pdf.PdfDocument])
$folder = AwaitOp ([Windows.Storage.StorageFolder]::GetFolderFromPathAsync('{dst}')) ([Windows.Storage.StorageFolder])
for ($i = 0; $i -lt $doc.PageCount; $i++) {{
  $page = $doc.GetPage($i)
  $name = 'page_{{0:D4}}.png' -f ($i + 1)
  $out = AwaitOp ($folder.CreateFileAsync($name, [Windows.Storage.CreationCollisionOption]::ReplaceExisting)) ([Windows.Storage.StorageFile])
  $stream = AwaitOp ($out.OpenAsync([Windows.Storage.FileAccessMode]::ReadWrite)) ([Windows.Storage.Streams.IRandomAccessStream])
  AwaitAct ($page.RenderToStreamAsync($stream))
  $stream.Dispose()
  $page.Dispose()
}}
Write-Output $doc.PageCount
"#,
        src = script_path(path),
        dst = script_path(cache)
    );
    let output = quiet("powershell")
        .args(["-NoProfile", "-Command", &script])
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        let encrypted = std::fs::read(path).ok().is_some_and(|b| b.windows(8).any(|w| w == b"/Encrypt"));
        return Err(if encrypted { "El PDF está protegido con contraseña.".into() } else { "No se pudo abrir el PDF.".into() });
    }
    let mut pages: Vec<PathBuf> = std::fs::read_dir(cache)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
        .collect();
    pages.sort();
    if pages.is_empty() {
        Err("No hay imágenes que leer aquí.".into())
    } else {
        Ok(pages)
    }
}

fn tray_loop() {
    use windows::core::w;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, GetCursorPos, GetMessageW,
        GetWindowLongPtrW, LoadIconW, PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
        SetWindowLongPtrW, TrackPopupMenu, TranslateMessage, AppendMenuW, CS_HREDRAW, GWLP_USERDATA, HMENU,
        IDI_APPLICATION, MF_STRING, MSG, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_LBUTTONDBLCLK,
        WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
    };

    const CALLBACK: u32 = WM_APP + 1;
    const SYNC: u32 = 0x8002;
    const OPEN: usize = 1;
    const QUIT: usize = 2;

    fn tray_icon() -> windows::Win32::UI::WindowsAndMessaging::HICON {
        use windows::core::PCWSTR;
        unsafe {
            let module = GetModuleHandleW(None).unwrap_or_default();
            LoadIconW(module, PCWSTR(1 as _)).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default()
        }
    }

    unsafe fn add_icon(hwnd: HWND) {
        unsafe {
        let mut data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: CALLBACK,
            hIcon: tray_icon(),
            ..Default::default()
        };
        let tip: Vec<u16> = "Foxy Viewer".encode_utf16().collect();
        for (i, ch) in tip.iter().take(127).enumerate() {
            data.szTip[i] = *ch;
        }
        let _ = Shell_NotifyIconW(NIM_ADD, &data);
        }
    }

    unsafe fn remove_icon(hwnd: HWND) {
        unsafe {
        let data = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            ..Default::default()
        };
        let _ = Shell_NotifyIconW(NIM_DELETE, &data);
        }
    }

    unsafe fn sync_icon(hwnd: HWND) {
        unsafe {
        if TRAY_VISIBLE.load(Ordering::SeqCst) {
            add_icon(hwnd);
        } else {
            remove_icon(hwnd);
        }
        }
    }

    unsafe extern "system" fn tray_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        unsafe {
        if msg == CALLBACK {
            match lp.0 as u32 {
                WM_LBUTTONUP | WM_LBUTTONDBLCLK => TRAY_OPEN.store(true, Ordering::SeqCst),
                WM_RBUTTONUP => {
                    let menu = CreatePopupMenu().unwrap_or(HMENU::default());
                    let labels = TRAY_LABELS.lock().map(|l| l.clone()).unwrap_or_default();
                    let _ = AppendMenuW(menu, MF_STRING, OPEN, &windows::core::HSTRING::from(&labels[0]));
                    let _ = AppendMenuW(menu, MF_STRING, QUIT, &windows::core::HSTRING::from(&labels[1]));
                    let mut point = windows::Win32::Foundation::POINT::default();
                    let _ = GetCursorPos(&mut point);
                    let _ = SetForegroundWindow(hwnd);
                    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, point.x, point.y, 0, hwnd, None);
                    let _ = PostMessageW(hwnd, WM_NULL, WPARAM(0), LPARAM(0));
                    let _ = DestroyMenu(menu);
                    if cmd.0 as usize == OPEN {
                        TRAY_OPEN.store(true, Ordering::SeqCst);
                    } else if cmd.0 as usize == QUIT {
                        TRAY_QUIT.store(true, Ordering::SeqCst);
                    }
                }
                _ => {}
            }
            return LRESULT(0);
        }
        if msg == 0x8003 {
            let text = std::fs::read_to_string(handoff_file()).unwrap_or_default();
            let _ = std::fs::remove_file(handoff_file());
            if !text.is_empty()
                && let Ok(mut slot) = HANDED.lock()
            {
                *slot = Some(PathBuf::from(text));
            }
            TRAY_OPEN.store(true, Ordering::SeqCst);
            return LRESULT(0);
        }
        if msg == SYNC {
            sync_icon(hwnd);
            return LRESULT(0);
        }
        let created = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as u32;
        if created != 0 && msg == created && TRAY_VISIBLE.load(Ordering::SeqCst) {
            add_icon(hwnd);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wp, lp)
        }
    }

    unsafe {
        let class = WNDCLASSW {
            style: CS_HREDRAW,
            lpfnWndProc: Some(tray_proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: w!("ProjectFoxyRsTray"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            Default::default(),
            w!("ProjectFoxyRsTray"),
            w!(""),
            Default::default(),
            0,
            0,
            0,
            0,
            None, // top-level, or TaskbarCreated never arrives
            None,
            class.hInstance,
            None,
        );
        let Ok(hwnd) = hwnd else { return };
        TRAY_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, created as isize);
        sync_icon(hwnd);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ocr_lines_keep_boxes() {
        let words = parse_ocr_words("Hola\t10\t20\t30\t12\nFoxy\t50\t20\t28\t12\n");
        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hola");
        assert_eq!(words[1].x, 50.0);
    }

    #[test]
    fn windows_ocr_reads_the_fixture() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(r"..\..\tests\fixtures\ocr_sample.png");
        let words = recognize_words(&file).unwrap();
        assert!(words.len() > 1 && words.iter().all(|w| w.w > 0.0 && w.h > 0.0), "{words:?}");
    }

    #[test]
    fn download_checks_the_sum() {
        let dir = std::env::temp_dir().join(format!("foxy-dl-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let url = |name: &str| format!("file:///{}", dir.join(name).display().to_string().replace('\\', "/"));
        let name = "ProjectFoxy-Setup-test.exe";
        std::fs::write(dir.join(name), "abc").unwrap();
        let release = UpdateRelease { version: "9".into(), installer_url: url(name), sums_url: url("SHA256SUMS.txt") };
        std::fs::write(dir.join("SHA256SUMS.txt"), format!("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  {name}\n")).unwrap();
        let progress = std::sync::atomic::AtomicU32::new(0);
        let got = download_setup(&release, &progress).unwrap();
        let _ = std::fs::remove_file(got);
        std::fs::write(dir.join(name), "tampered").unwrap();
        assert!(download_setup(&release, &progress).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn release_keeps_only_github_setup() {
        let body = r#"{
          "tag_name": "v0.3.19",
          "assets": [
            {"browser_download_url": "https://evil.example/ProjectFoxy-Setup-0.3.19.exe"},
            {"browser_download_url": "https://github.com/VuloB1/ProjectFoxy-rs/releases/download/v0.3.19/ProjectFoxy-Setup-0.3.19.exe"},
            {"browser_download_url": "https://github.com/VuloB1/ProjectFoxy-rs/releases/download/v0.3.19/SHA256SUMS.txt"}
          ]
        }"#;
        let release = parse_release(body).unwrap();
        assert_eq!(release.version, "0.3.19");
        assert!(release.installer_url.ends_with("ProjectFoxy-Setup-0.3.19.exe"));
        assert!(release.sums_url.ends_with("SHA256SUMS.txt"));
    }

    #[test]
    fn sums_find_the_setup_hash() {
        assert!(is_newer("0.10.0", "0.9.3") && !is_newer("0.1.0", "0.1.0"));
        let sums = "\nabc123  ProjectFoxy-Setup-0.3.19.exe\nfff  other.zip\n";
        assert_eq!(expected_sum(sums, "ProjectFoxy-Setup-0.3.19.exe").as_deref(), Some("abc123"));
    }
}
