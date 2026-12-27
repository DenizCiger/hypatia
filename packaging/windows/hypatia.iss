; The installer: for one user, without administrator. Compiled by packaging/windows/bundle.
[Setup]
AppId={{6B0B3E7C-5B0E-4C49-9E0E-9E1C4C2F9A51}
AppName=Hypatia
AppVersion={#Version}
AppPublisher=Hypatia
AppPublisherURL=https://github.com/DenizCiger/hypatia
DefaultDirName={autopf}\Hypatia
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
LicenseFile=..\..\LICENSE
SetupIconFile=hypatia.ico
UninstallDisplayIcon={app}\Hypatia.exe
SourceDir=.
OutputDir=..\..\dist
OutputBaseFilename=Hypatia-{#Version}-Windows-Setup
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ChangesAssociations=yes

[Languages]
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktop"; Description: "Symbol auf dem Desktop"; Flags: unchecked
Name: "mcdx"; Description: "Arbeitsblätter (.mcdx) mit Hypatia öffnen (statt mit Mathcad, falls es installiert ist)"; Flags: unchecked

[Files]
Source: "..\..\dist\Hypatia\*"; DestDir: "{app}"; Flags: recursesubdirs ignoreversion

[Icons]
Name: "{autoprograms}\Hypatia"; Filename: "{app}\Hypatia.exe"
Name: "{autodesktop}\Hypatia"; Filename: "{app}\Hypatia.exe"; Tasks: desktop

[Registry]
; Always among "Öffnen mit"; the usual program for these files only if wanted.
Root: HKA; Subkey: "Software\Classes\Hypatia.Arbeitsblatt"; ValueType: string; ValueData: "Mathcad-Prime-Arbeitsblatt"; Flags: uninsdeletekey
Root: HKA; Subkey: "Software\Classes\Hypatia.Arbeitsblatt\DefaultIcon"; ValueType: string; ValueData: "{app}\Hypatia.exe,0"
Root: HKA; Subkey: "Software\Classes\Hypatia.Arbeitsblatt\shell\open\command"; ValueType: string; ValueData: """{app}\Hypatia.exe"" ""%1"""
Root: HKA; Subkey: "Software\Classes\.mcdx\OpenWithProgids"; ValueType: string; ValueName: "Hypatia.Arbeitsblatt"; ValueData: ""; Flags: uninsdeletevalue
Root: HKA; Subkey: "Software\Classes\.mcdx"; ValueType: string; ValueData: "Hypatia.Arbeitsblatt"; Tasks: mcdx; Flags: uninsdeletevalue

[Run]
Filename: "{app}\Hypatia.exe"; Description: "Hypatia starten"; Flags: postinstall nowait skipifsilent
