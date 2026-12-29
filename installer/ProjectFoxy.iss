; Installs beside the C++/Qt Foxy Viewer: its own AppId, folder and registry keys.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#define AppName "Foxy Viewer RS"
#define AppExe "ProjectFoxy.exe"

[Setup]
AppId={{B295A33F-2F23-4CCA-815B-E89611E4B849}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher=Vulito
AppCopyright=Copyright (C) 2026 Enrique Ignacio Fuentes Nuñez (Vulito). GPL-3.0-or-later.
VersionInfoVersion={#AppVersion}.0
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\{#AppExe}
UninstallDisplayName={#AppName}
WizardImageFile=art\welcome-100.bmp,art\welcome-125.bmp,art\welcome-150.bmp,art\welcome-175.bmp,art\welcome-200.bmp
WizardSmallImageFile=art\small-100.bmp,art\small-125.bmp,art\small-150.bmp,art\small-175.bmp,art\small-200.bmp
SetupIconFile=..\assets\icons\icon.ico
OutputDir=..\dist\installer
OutputBaseFilename=ProjectFoxy-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes
RestartApplications=no
ChangesAssociations=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"
Name: "spanish"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"
Name: "korean"; MessagesFile: "compiler:Languages\Korean.isl"
Name: "japanese"; MessagesFile: "compiler:Languages\Japanese.isl"

[CustomMessages]
english.TaskAssoc=Let Foxy Viewer RS open images (shows up in "Open with" and in Default apps)
english.TaskAssocGroup=Images:
english.ImageType=Image (Foxy Viewer RS)
english.AppDescription=Image viewer and editor
english.RunDefaultApps=Choose Foxy Viewer RS as the default app for images
spanish.TaskAssoc=Permitir abrir imágenes con Foxy Viewer RS (aparece en «Abrir con» y en Aplicaciones predeterminadas)
spanish.TaskAssocGroup=Imágenes:
spanish.ImageType=Imagen (Foxy Viewer RS)
spanish.AppDescription=Visor y editor de imágenes
spanish.RunDefaultApps=Elegir Foxy Viewer RS como programa predeterminado para las imágenes
brazilianportuguese.TaskAssoc=Permitir abrir imagens com o Foxy Viewer RS (aparece em "Abrir com" e em Aplicativos padrão)
brazilianportuguese.TaskAssocGroup=Imagens:
brazilianportuguese.ImageType=Imagem (Foxy Viewer RS)
brazilianportuguese.AppDescription=Visualizador e editor de imagens
brazilianportuguese.RunDefaultApps=Escolher o Foxy Viewer RS como aplicativo padrão para imagens
korean.TaskAssoc=Foxy Viewer RS로 이미지 열기 허용("연결 프로그램" 및 기본 앱에 표시됨)
korean.TaskAssocGroup=이미지:
korean.ImageType=이미지 (Foxy Viewer RS)
korean.AppDescription=이미지 뷰어 및 편집기
korean.RunDefaultApps=Foxy Viewer RS를 이미지의 기본 앱으로 선택
japanese.TaskAssoc=Foxy Viewer RS で画像を開けるようにする（「プログラムから開く」と既定のアプリに表示されます）
japanese.TaskAssocGroup=画像:
japanese.ImageType=画像 (Foxy Viewer RS)
japanese.AppDescription=画像ビューアーとエディター
japanese.RunDefaultApps=Foxy Viewer RS を画像の既定のアプリに選ぶ

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "assoc"; Description: "{cm:TaskAssoc}"; GroupDescription: "{cm:TaskAssocGroup}"

[Files]
Source: "..\dist\ProjectFoxy\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

; the picture of the last page, which is not the one of the first
Source: "art\finish.bmp"; Flags: dontcopy

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; Tasks: desktopicon

[Registry]
; the type "an image of Foxy Viewer RS": its icon and how to open it
Root: HKA; Subkey: "Software\Classes\ProjectFoxyRs.Image"; ValueType: string; ValueName: ""; ValueData: "{cm:ImageType}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\ProjectFoxyRs.Image\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\{#AppExe},0"; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\ProjectFoxyRs.Image\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\{#AppExe}"" ""%1"""; Tasks: assoc
; "Open with" for each type the program reads
Root: HKA; Subkey: "Software\Classes\.jpg\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.jpeg\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.png\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.webp\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.tif\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.tiff\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.bmp\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.gif\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.ico\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.heic\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.cbz\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.heif\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.avif\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.cr2\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.cr3\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.nef\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.arw\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.dng\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.orf\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.rw2\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.raf\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.srw\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.pef\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
Root: HKA; Subkey: "Software\Classes\.raw\OpenWithProgids"; ValueType: string; ValueName: "ProjectFoxyRs.Image"; ValueData: ""; Flags: uninsdeletevalue; Tasks: assoc
; the program as an option in Settings > Default apps
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities"; ValueType: string; ValueName: "ApplicationName"; ValueData: "{#AppName}"; Flags: uninsdeletekey; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities"; ValueType: string; ValueName: "ApplicationDescription"; ValueData: "{cm:AppDescription}"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jpg"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".jpeg"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".png"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".webp"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tif"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".tiff"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".bmp"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".gif"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".ico"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".heic"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cbz"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".heif"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".avif"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cr2"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".cr3"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".nef"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".arw"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".dng"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".orf"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".rw2"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".raf"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".srw"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".pef"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\ProjectFoxyRs\Capabilities\FileAssociations"; ValueType: string; ValueName: ".raw"; ValueData: "ProjectFoxyRs.Image"; Tasks: assoc
Root: HKA; Subkey: "Software\RegisteredApplications"; ValueType: string; ValueName: "{#AppName}"; ValueData: "Software\ProjectFoxyRs\Capabilities"; Flags: uninsdeletevalue; Tasks: assoc
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: none; ValueName: "ProjectFoxyRs"; Flags: uninsdeletevalue dontcreatekey

[Run]
Filename: "ms-settings:defaultapps"; Description: "{cm:RunDefaultApps}"; Flags: postinstall shellexec skipifsilent unchecked; Tasks: assoc
Filename: "{app}\{#AppExe}"; Description: "{cm:LaunchProgram,{#AppName}}"; Flags: nowait postinstall skipifsilent
; the program updating itself runs this installer silently (/update=1): start it again, as the person and not as the
; administrator this installer may be running as (an elevated program cannot be closed by the next, normal update)
Filename: "{app}\{#AppExe}"; Flags: nowait runasoriginaluser; Check: IsSelfUpdate

[Code]
function IsSelfUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

// The welcome page and the "installation complete" page show the same picture by default: give the last one its own.
procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID = wpFinished then
  begin
    ExtractTemporaryFile('finish.bmp');
    WizardForm.WizardBitmapImage2.Stretch := True;
    WizardForm.WizardBitmapImage2.Bitmap.LoadFromFile(ExpandConstant('{tmp}\finish.bmp'));
  end;
end;
