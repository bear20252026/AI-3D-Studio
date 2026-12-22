; Inno Setup installer script for AI-3D-Studio (optional Windows installer).
;
; This is a reference configuration. It is NOT built by the default release
; workflow; the portable zip produced by scripts\package_release.ps1 is the
; primary Windows artifact. Build locally with Inno Setup 6 when the
; runtime binaries and bundled libraries are finalized.
;
; Usage:
;   ISCC.exe installer\windows-installer.iss

#define AppName "AI-3D-Studio"
#define AppVersion "0.1.0"
#define AppPublisher "AI-3D-Studio contributors"
#define SourceRoot "..\dist\stage-windows"

[Setup]
AppId={{B7E4C2A1-9F3D-4C6B-8A2E-1D5F6A7B8C9D}
AppName={#AppName}
AppVersion={#AppVersion}
AppPublisher={#AppPublisher}
DefaultDirName={autopf}\AI-3D-Studio
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
OutputDir=..\dist
OutputBaseFilename=ai3d-studio-{#AppVersion}-windows-setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64

[Files]
Source: "{#SourceRoot}\bin\*.exe"; DestDir: "{app}\bin"; Flags: recursesubdirs
Source: "{#SourceRoot}\lib\*.dll"; DestDir: "{app}\lib"; Flags: recursesubdirs skipifsourcedoesntexist
Source: "{#SourceRoot}\hdri\*"; DestDir: "{app}\hdri"; Flags: recursesubdirs skipifsourcedoesntexist
Source: "{#SourceRoot}\README.md"; DestDir: "{app}"; Flags: skipifsourcedoesntexist

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\bin\studio-viewer.exe"
Name: "{group}\Uninstall {#AppName}"; Filename: "{uninstallexe}"

[Run]
Filename: "{app}\bin\studio-viewer.exe"; Description: "Launch {#AppName}"; Flags: postinstall nowait skipifsilent
