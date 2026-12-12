// The look of Files (Folio), Omarchy's file manager, as an option: line
// icons (Ajustes → Apariencia → Estilo de iconos) and Omarchy's font
// (Tipografía).
#include "icons.h"
#include "lineicons.h"
#include "settings.h"
#include "theme.h"
#include <QApplication>
#include <QDir>
#include <QFile>
#include <QStandardPaths>
#include <QTest>

namespace {
// Pixels painted, and how close the most saturated one is to `want`.
struct Ink {
    int painted = 0;
    bool hasColour = false;
};
Ink inkOf(const QIcon &icon, const QColor &want)
{
    const QImage img = icon.pixmap(48, 48).toImage().convertToFormat(QImage::Format_ARGB32);
    Ink out;
    for (int y = 0; y < img.height(); ++y)
        for (int x = 0; x < img.width(); ++x) {
            const QColor c = img.pixelColor(x, y);
            if (c.alpha() < 200) continue;
            ++out.painted;
            if (std::abs(c.red() - want.red()) + std::abs(c.green() - want.green()) + std::abs(c.blue() - want.blue()) < 30) out.hasColour = true;
        }
    return out;
}

void write(const QString &path, const QByteArray &text)
{
    QDir().mkpath(QFileInfo(path).path());
    QFile f(path);
    QVERIFY(f.open(QIODevice::WriteOnly | QIODevice::Truncate));
    f.write(text);
}
} // namespace

class TestFilesStyle : public QObject {
    Q_OBJECT
private slots:
    void initTestCase()
    {
        Theme::get().load();
        Theme::get().applyToApp();
    }

    // Every icon Luna asks for has its own drawing, not the blank page.
    void everyIconHasALine()
    {
        const QStringList names = {
            // Icons::ui
            "back", "forward", "up", "search", "menu", "icons", "compact", "list", "details", "tree", "columns", "split", "sidebar", "sort",
            "refresh", "close", "eject", "newfolder", "newtab", "terminal", "settings", "edit", "copy", "cut", "paste", "trash", "info", "open",
            "lock", "star", "restore", "network", "crumbs", "chevron", "hidden", "zoomin", "zoomout", "cancel", "play", "disk", "image", "phone",
            "git", "archive", "history", "plus", "check", "unlock", "branch", "pause",
            // places and sidebar
            "home", "desktop", "documents", "downloads", "music", "pictures", "videos", "trash-full", "drive", "usb", "root", "bookmark",
            "projects", "dropbox", "recent", "starred", "bookmark-add", "templates", "public", "cloud", "code", "games", "books", "work", "folder",
            "add",
            // file kinds
            "file", "spreadsheet", "presentation", "font", "database", "package", "executable", "disc"};
        for (const QString &n : names) {
            QVERIFY2(!LineIcons::path(n, false).isEmpty(), qPrintable(n));
            QVERIFY2(!LineIcons::path(n, true).isEmpty(), qPrintable(n));
        }
        QVERIFY(LineIcons::path("no-such-icon", true).isEmpty());
    }

    void kindsLikeFiles()
    {
        const QList<QPair<const char *, const char *>> cases = {
            {"inode/directory", "folder"},
            {"image/png", "pictures"},
            {"video/x-matroska", "videos"},
            {"audio/flac", "music"},
            {"application/pdf", "documents"},
            {"text/plain", "documents"},
            {"text/x-csrc", "code"},
            {"application/json", "code"},
            {"application/zip", "archive"},
            {"application/x-zstd-compressed-tar", "archive"},
            {"application/x-iso9660-image", "disc"},
            {"application/vnd.oasis.opendocument.spreadsheet", "spreadsheet"},
            {"application/vnd.openxmlformats-officedocument.presentationml.presentation", "presentation"},
            {"font/ttf", "font"},
            {"application/vnd.sqlite3", "database"},
            {"application/vnd.flatpak.ref", "package"},
            {"application/x-executable", "executable"},
            {"application/octet-stream", "file"},
        };
        for (const auto &c : cases) QCOMPARE(LineIcons::kindForMime(c.first), QString(c.second));
    }

    // Folders in the accent, files in the dimmer text colour, as Files paints them.
    void linesArePaintedInTheThemeColours()
    {
        Settings::get().iconStyle = 2;
        Icons::get().reload();
        const Ink folder = inkOf(Icons::get().forMime("inode/directory"), Theme::get().accent);
        QVERIFY(folder.painted > 40);
        QVERIFY(folder.hasColour);
        const Ink pdf = inkOf(Icons::get().forMime("application/pdf"), Theme::get().fgDim);
        QVERIFY(pdf.painted > 40);
        QVERIFY(pdf.hasColour);
        QVERIFY(inkOf(Icons::get().sidebar("downloads"), Theme::get().fg).hasColour);
    }

    // Toolbar buttons are made once: their icon changes with the style anyway.
    void toolbarIconsFollowTheStyle()
    {
        const QIcon back = Icons::get().ui("back");
        Settings::get().iconStyle = 0;
        const QImage glyph = back.pixmap(24, 24).toImage();
        Settings::get().iconStyle = 2;
        const QImage line = back.pixmap(24, 24).toImage();
        QVERIFY(glyph != line);
        QVERIFY(inkOf(back, Theme::get().fg).painted > 10);
        Settings::get().iconStyle = 0;
        Icons::get().reload();
    }

    void omarchyFontIsRead()
    {
        const QString config = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
        QVERIFY(config.startsWith(QDir::homePath()));   // the test's own HOME, never the real one
        write(config + "/fontconfig/fonts.conf", R"(<?xml version="1.0"?>
<!DOCTYPE fontconfig SYSTEM "fonts.dtd">
<fontconfig>
  <match target="pattern">
    <test name="family" qual="any">
      <string>monospace</string>
    </test>
    <edit name="family" mode="prepend_first" binding="strong">
      <string>Hack Nerd Font</string>
    </edit>
  </match>
</fontconfig>
)");
        write(config + "/omarchy/shell.toml", "[bar]\nbase-size = 99\n\n[font]\nbase-size = 13\n");
        const Theme::Font f = Theme::omarchyFont();
        QCOMPARE(f.family, QString("Hack Nerd Font"));
        QCOMPARE(f.pt, 13.0);

        Settings::get().uiFont = 1;
        Theme::get().applyToApp();
        QCOMPARE(QApplication::font().family(), QString("Hack Nerd Font"));
        QCOMPARE(QApplication::font().pointSizeF(), 13.0);
        // the classes the desktop gives their own font follow too (the views
        // stayed in Adwaita Sans while everything else changed)
        for (const char *c : {"QAbstractItemView", "QListView", "QMenu", "QLabel", "QToolButton"})
            QCOMPARE(QApplication::font(c).family(), QString("Hack Nerd Font"));
        Settings::get().uiFont = 0;   // and back to the system's
        Theme::get().applyToApp();
        QVERIFY(QApplication::font().family() != "Hack Nerd Font");
        QVERIFY(QApplication::font("QAbstractItemView").family() != "Hack Nerd Font");
    }
};

QTEST_MAIN(TestFilesStyle)
#include "tst_filesstyle.moc"
