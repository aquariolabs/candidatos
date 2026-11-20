; Instalador do Candidatos (Inno Setup). Gerado pelo GitHub Actions.
#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif

[Setup]
AppId={{6B0D6F3E-4C1A-4E43-9C55-7C4C2C1A9E11}
AppName=Candidatos
AppVersion={#AppVersion}
AppPublisher=Aquario Labs
DefaultDirName={localappdata}\Programs\Candidatos
DefaultGroupName=Candidatos
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
OutputDir=..\dist
OutputBaseFilename=Candidatos-Setup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
ArchitecturesInstallIn64BitMode=x64compatible
ArchitecturesAllowed=x64compatible
UninstallDisplayIcon={app}\candidatos.exe

[Languages]
Name: "brazilianportuguese"; MessagesFile: "compiler:Languages\BrazilianPortuguese.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"

[Files]
Source: "..\target\release\candidatos.exe"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Candidatos"; Filename: "{app}\candidatos.exe"
Name: "{autodesktop}\Candidatos"; Filename: "{app}\candidatos.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\candidatos.exe"; Description: "{cm:LaunchProgram,Candidatos}"; Flags: nowait postinstall skipifsilent
