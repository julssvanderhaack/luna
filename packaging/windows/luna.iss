; Instalador de Luna para Windows: en Archivos de programa y para todos los usuarios.
; Se crea con `packaging\windows\build.ps1`.
;
; No cambia con qué se abren las carpetas: eso lo elige cada usuario en Luna, en
; Ajustes › Comportamiento. Aquí solo se registra la acción «Abrir en Luna», que es la que se usa
; entonces. Al desinstalar desaparece, y quien la tuviera puesta vuelve al Explorador.

#ifndef Version
  #error Falta la versión: usa packaging\windows\build.ps1
#endif
#ifndef Programa
  #error Falta el programa: usa packaging\windows\build.ps1
#endif

[Setup]
AppId={{3D1B7E0C-5C0B-4B0E-9C55-6C6D9A6B1F27}
AppName=Luna
AppVersion={#Version}
AppVerName=Luna {#Version}
AppPublisher=Luna
AppPublisherURL=https://github.com/julssvanderhaack/luna
DefaultDirName={autopf}\Luna
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
; Con Luna abierta podría haber una copia a medias: se pide que se cierre.
AppMutex=LunaAbierta,Global\LunaAbierta
; La que espera sin ventana al iniciar sesión (--free-win-e) no se puede cerrar a mano.
CloseApplications=force
RestartApplications=no
ChangesAssociations=yes
SetupIconFile=..\..\crates\luna\assets\luna.ico
UninstallDisplayIcon={app}\luna.exe
UninstallDisplayName=Luna
VersionInfoVersion={#Version}
WizardStyle=modern
Compression=lzma2
SolidCompression=yes
OutputBaseFilename=luna-{#Version}-windows-x86_64-setup

[Languages]
Name: "es"; MessagesFile: "compiler:Languages\Spanish.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
es.OpenInLuna=Abrir en Luna
en.OpenInLuna=Open in Luna

[Messages]
es.FinishedLabel=Luna ya está instalada.%n%nSi quieres que abra tus carpetas en lugar del Explorador, márcalo en Luna: Ajustes › Comportamiento. Cada usuario elige lo suyo.
en.FinishedLabel=Luna is now installed.%n%nIf you want it to open your folders instead of File Explorer, turn it on in Luna: Settings › Behavior. Each user chooses for themselves.

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Programa}"; DestDir: "{app}"; DestName: "luna.exe"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
; El mismo identificador que usa la ventana, para que la barra de tareas las junte.
Name: "{autoprograms}\Luna"; Filename: "{app}\luna.exe"; AppUserModelID: "Luna.GestorDeArchivos"
Name: "{autodesktop}\Luna"; Filename: "{app}\luna.exe"; AppUserModelID: "Luna.GestorDeArchivos"; Tasks: desktopicon

[Registry]
; Tienen que coincidir con `luna-platform/src/default_manager.rs`.
Root: HKLM; Subkey: "Software\Classes\Directory\shell\luna"; ValueType: string; ValueData: "{cm:OpenInLuna}"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\Directory\shell\luna"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\luna.exe"",0"
Root: HKLM; Subkey: "Software\Classes\Directory\shell\luna\command"; ValueType: string; ValueData: """{app}\luna.exe"" ""%1"""
Root: HKLM; Subkey: "Software\Classes\Drive\shell\luna"; ValueType: string; ValueData: "{cm:OpenInLuna}"; Flags: uninsdeletekey
Root: HKLM; Subkey: "Software\Classes\Drive\shell\luna"; ValueType: string; ValueName: "Icon"; ValueData: """{app}\luna.exe"",0"
Root: HKLM; Subkey: "Software\Classes\Drive\shell\luna\command"; ValueType: string; ValueData: """{app}\luna.exe"" ""%1"""
; `luna` en Ejecutar (Win+R).
Root: HKLM; Subkey: "Software\Microsoft\Windows\CurrentVersion\App Paths\luna.exe"; ValueType: string; ValueData: "{app}\luna.exe"; Flags: uninsdeletekey

[Run]
Filename: "{app}\luna.exe"; Description: "{cm:LaunchProgram,Luna}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Nadie con la sesión abierta se queda con las carpetas o Win+E apuntando a un programa que ya no está.
Filename: "{app}\luna.exe"; Parameters: "--forget-users"; RunOnceId: "ForgetUsers"; Flags: waituntilterminated
