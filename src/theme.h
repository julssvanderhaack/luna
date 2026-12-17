// Colours from the active Omarchy theme (colors.toml).
#pragma once
#include <QColor>
#include <QString>
#include <QVector>

struct Theme {
    QColor bg, bgDark, bgLight, fg, fgDim, accent, selection, muted;
    QColor red, yellow, green, cyan, blue, magenta, orange;
    // A folder tile's fill, as Files (Folio) computes it: the theme's
    // lighter_background, raised until it stands off the pane (1.4:1).
    QColor folderFill;
    QColor ansi[16];   // terminal palette (the theme's ghostty.conf, else colors.toml)
    bool dark = true;
    int generation = 0;   // bumped by load(): windows compare it to notice a new theme
    QString mono, nerd;   // monospace UI font, Nerd Font for glyph icons
    // Luna drops Qt's gtk3 platform theme (it loads GTK itself: ~20 MB and five
    // threads); then the desktop's font and cursor blink come from here.
    bool ownDesktopSettings = false;

    static Theme &get();
    void load();
    QString styleSheet() const;
    void applyToApp() const;   // palette and style sheet of the whole application
    // org.gnome.desktop.interface <key>, unquoted; read with one gsettings call
    // per theme load (empty without gsettings).
    static QString desktopSetting(const QString &key);
    // Omarchy's font, the one Files (Folio) uses: the family fontconfig gives
    // "monospace" in ~/.config/fontconfig/fonts.conf (omarchy-font-set writes
    // it) and [font] base-size from ~/.config/omarchy/shell.toml.
    struct Font {
        QString family;
        double pt = 0;
    };
    static Font omarchyFont();
};
