# Traductor egipcio

App de bandeja para Windows: seleccionas texto en cualquier programa (Word,
Teams, el navegador), pulsas **Ctrl+Alt+E** y aparece una ventanita junto al
cursor con la frase en árabe egipcio, su transliteración, lo que significa y
las palabras clave. «Escuchar» la pronuncia; «Despacio», al 75 %.

La traducción y la voz las pone el servidor de
[arabe_cuadernillos](https://github.com/xamante/arabe_cuadernillos)
(`POST /translate`), el mismo de la web de aprendizaje. Esta app solo captura
el texto, llama al servidor y enseña el resultado.

## Instalar

1. En la pestaña **Actions** de este repo, abre el último run verde de
   «Instalador de Windows» y descarga el artefacto `Traductor-egipcio-windows`.
2. Ejecuta el `.exe` (instala solo para tu usuario, sin permisos de
   administrador) o el `.msi`. Como no está firmado, Windows SmartScreen
   avisará: «Más información» → «Ejecutar de todas formas».
3. La primera vez se abren los Ajustes: pon la dirección de la web (la de
   Railway), el `APP_TOKEN` y pulsa «Probar conexión».

El token se guarda en el Administrador de credenciales de Windows; la
dirección y el atajo, en `%APPDATA%\com.xamante.arabtranslator\settings.json`.

## Cómo funciona

- **Captura** (`src-tauri/src/capture.rs`): espera a que sueltes las teclas
  del atajo, manda Ctrl+C a la ventana activa, lee el portapapeles y devuelve
  el texto que tenía antes.
- **Ventanita** (`ui/popup.*`): se coloca junto al cursor, se cierra con Esc o
  al hacer clic fuera.
- **Bandeja**: «Traducir el portapapeles», «Ajustes…» y «Salir».
- Solo se envía texto cuando pulsas el atajo, nunca de forma automática.
  Máximo 400 caracteres.

## Desarrollo

Necesitas Rust y Node. En Windows:

    cd src-tauri
    npx @tauri-apps/cli@2 dev      # con recarga
    npx @tauri-apps/cli@2 build    # instaladores en target/release/bundle
