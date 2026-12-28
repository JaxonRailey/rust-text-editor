; "Apri con" in Esplora file. No file type changes its default program:
; fileAssociations of Tauri is not used for that reason.

!macro TEXT_TYPE EXT
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe\SupportedTypes" ".${EXT}" ""
!macroend

!macro NSIS_HOOK_POSTINSTALL
  ; The program offered by "Apri con", for the types listed below.
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe" "FriendlyAppName" "${PRODUCTNAME}"
  WriteRegStr SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe\shell\open\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
  !insertmacro TEXT_TYPE "bat"
  !insertmacro TEXT_TYPE "c"
  !insertmacro TEXT_TYPE "cfg"
  !insertmacro TEXT_TYPE "cmd"
  !insertmacro TEXT_TYPE "conf"
  !insertmacro TEXT_TYPE "cpp"
  !insertmacro TEXT_TYPE "cs"
  !insertmacro TEXT_TYPE "css"
  !insertmacro TEXT_TYPE "csv"
  !insertmacro TEXT_TYPE "env"
  !insertmacro TEXT_TYPE "go"
  !insertmacro TEXT_TYPE "h"
  !insertmacro TEXT_TYPE "hpp"
  !insertmacro TEXT_TYPE "htm"
  !insertmacro TEXT_TYPE "html"
  !insertmacro TEXT_TYPE "ini"
  !insertmacro TEXT_TYPE "java"
  !insertmacro TEXT_TYPE "js"
  !insertmacro TEXT_TYPE "json"
  !insertmacro TEXT_TYPE "jsx"
  !insertmacro TEXT_TYPE "kt"
  !insertmacro TEXT_TYPE "less"
  !insertmacro TEXT_TYPE "log"
  !insertmacro TEXT_TYPE "lua"
  !insertmacro TEXT_TYPE "md"
  !insertmacro TEXT_TYPE "php"
  !insertmacro TEXT_TYPE "ps1"
  !insertmacro TEXT_TYPE "py"
  !insertmacro TEXT_TYPE "rb"
  !insertmacro TEXT_TYPE "rs"
  !insertmacro TEXT_TYPE "scss"
  !insertmacro TEXT_TYPE "sh"
  !insertmacro TEXT_TYPE "sql"
  !insertmacro TEXT_TYPE "svelte"
  !insertmacro TEXT_TYPE "swift"
  !insertmacro TEXT_TYPE "toml"
  !insertmacro TEXT_TYPE "ts"
  !insertmacro TEXT_TYPE "tsx"
  !insertmacro TEXT_TYPE "txt"
  !insertmacro TEXT_TYPE "vue"
  !insertmacro TEXT_TYPE "xml"
  !insertmacro TEXT_TYPE "yaml"
  !insertmacro TEXT_TYPE "yml"
  ; The entry of the right click on any file.
  WriteRegStr SHCTX "Software\Classes\*\shell\TextEditor" "" "Apri con ${PRODUCTNAME}"
  WriteRegStr SHCTX "Software\Classes\*\shell\TextEditor" "Icon" '"$INSTDIR\${MAINBINARYNAME}.exe",0'
  WriteRegStr SHCTX "Software\Classes\*\shell\TextEditor\command" "" '"$INSTDIR\${MAINBINARYNAME}.exe" "%1"'
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegKey SHCTX "Software\Classes\Applications\${MAINBINARYNAME}.exe"
  DeleteRegKey SHCTX "Software\Classes\*\shell\TextEditor"
!macroend
