#include "theme.h"
#include "settings.h"
#include <QApplication>
#include <algorithm>
#include <cmath>
#include <QDir>
#include <QFile>
#include <QFontInfo>
#include <QStandardPaths>
#include <QFontDatabase>
#include <QHash>
#include <QPalette>
#include <QProcess>
#include <QRegularExpression>
#include <QTextStream>

Theme &Theme::get()
{
    static Theme t;
    return t;
}

static QHash<QString, QString> readColors()
{
    QHash<QString, QString> c;
    for (const QString &p : {QDir::homePath() + "/.local/state/omarchy/current/theme/colors.toml",
                             QDir::homePath() + "/.config/omarchy/current/theme/colors.toml"}) {
        QFile f(p);
        if (!f.open(QIODevice::ReadOnly)) continue;
        static const QRegularExpression re("^\\s*([A-Za-z_]+)\\s*=\\s*\"([^\"]*)\"");
        QTextStream in(&f);
        while (!in.atEnd()) {
            auto m = re.match(in.readLine());
            if (m.hasMatch()) c.insert(m.captured(1), m.captured(2));
        }
        break;
    }
    return c;
}

static QHash<QString, QString> &desktopCache()
{
    static QHash<QString, QString> c;
    return c;
}
static bool desktopRead = false;

QString Theme::desktopSetting(const QString &key)
{
    if (!desktopRead) {
        desktopRead = true;
        QProcess p;
        p.start("gsettings", {"list-recursively", "org.gnome.desktop.interface"});
        if (p.waitForFinished(1500))
            for (const QString &line : QString::fromUtf8(p.readAllStandardOutput()).split('\n')) {
                const QStringList f = line.split(' ');
                if (f.size() < 3) continue;
                QString v = f.mid(2).join(' ');
                if (v.size() >= 2 && v.startsWith('\'') && v.endsWith('\'')) v = v.mid(1, v.size() - 2);
                desktopCache().insert(f.at(1), v);
            }
    }
    return desktopCache().value(key);
}

// WCAG relative luminance and contrast, as Files (Folio) uses them.
static double luminance(const QColor &c)
{
    auto lin = [](double v) { return v <= .04045 ? v / 12.92 : std::pow((v + .055) / 1.055, 2.4); };
    return .2126 * lin(c.redF()) + .7152 * lin(c.greenF()) + .0722 * lin(c.blueF());
}

static QColor mix(const QColor &a, const QColor &b, double t)
{
    return QColor::fromRgbF(a.redF() * (1 - t) + b.redF() * t, a.greenF() * (1 - t) + b.greenF() * t,
                            a.blueF() * (1 - t) + b.blueF() * t);
}

static double contrast(const QColor &a, const QColor &b)
{
    const double x = luminance(a), y = luminance(b);
    return (std::max(x, y) + .05) / (std::min(x, y) + .05);
}

// The ink when it already reads at `need` on the ground, else the least mix
// toward black or white that does (Folio's ensureRatio).
static QColor ensureContrast(const QColor &ink, const QColor &ground, double need)
{
    if (contrast(ink, ground) >= need) return ink;
    const QColor toward = luminance(ground) > .179 ? QColor(Qt::black) : QColor(Qt::white);
    double low = 0, high = 1;
    QColor best = toward;
    for (int i = 0; i < 18; ++i) {
        const double mid = (low + high) / 2;
        const QColor c = mix(ink, toward, mid);
        if (contrast(c, ground) >= need) {
            best = c;
            high = mid;
        } else {
            low = mid;
        }
    }
    // rounding to eight bits may fall just short: step on until it reads
    QColor out = best.toRgb();
    for (int i = 0; i < 255 && contrast(out, ground) < need; ++i)
        out = mix(out, toward, 1.0 / 255).toRgb();
    return out;
}

void Theme::load()
{
    ++generation;
    desktopRead = false;   // a new theme may bring a new icon theme or font
    desktopCache().clear();
    auto c = readColors();
    auto col = [&](const char *k, const QString &fallback) {
        QColor q(c.value(k, fallback));
        return q.isValid() ? q : QColor(fallback);
    };
    bg = col("background", "#1a1b26");
    bgDark = col("dark_background", bg.darker(125).name());
    bgLight = col("lighter_background", bg.lighter(140).name());
    fg = col("foreground", "#c0caf5");
    fgDim = col("dark_foreground", "#7a7f9a");
    accent = col("accent", "#7aa2f7");
    selection = col("selection", bgLight.name());
    muted = col("muted", bgLight.lighter(130).name());
    red = col("red", "#f7768e");
    yellow = col("yellow", "#e0af68");
    green = col("green", "#9ece6a");
    cyan = col("cyan", "#7dcfff");
    blue = col("blue", "#7aa2f7");
    magenta = col("magenta", "#bb9af7");
    orange = col("orange", "#ff9e64");
    // Terminal palette: the themes ship it complete for ghostty; colors.toml
    // lacks black/white, so it is only the fallback.
    const QColor base[8] = {bgDark, red, green, yellow, blue, magenta, cyan, fg};
    const char *bright[8] = {"", "bright_red", "bright_green", "bright_yellow", "bright_blue", "bright_magenta", "bright_cyan", ""};
    for (int i = 0; i < 8; ++i) {
        ansi[i] = base[i];
        ansi[i + 8] = i == 0 ? muted : i == 7 ? col("bright_foreground", fg.name()) : col(bright[i], base[i].name());
    }
    for (const QString &p : {QDir::homePath() + "/.local/state/omarchy/current/theme/ghostty.conf",
                             QDir::homePath() + "/.config/omarchy/current/theme/ghostty.conf"}) {
        QFile f(p);
        if (!f.open(QIODevice::ReadOnly)) continue;
        static const QRegularExpression re("^\\s*palette\\s*=\\s*(\\d+)\\s*=\\s*(#[0-9A-Fa-f]{6})");
        QTextStream in(&f);
        while (!in.atEnd())
            if (auto m = re.match(in.readLine()); m.hasMatch() && m.captured(1).toInt() < 16) ansi[m.captured(1).toInt()] = QColor(m.captured(2));
        break;
    }
    if (const QColor own(Settings::get().accentColor); own.isValid()) accent = own;   // the user's choice wins
    dark = bg.lightness() < 128;
    {
        // Folio: the theme's lighter_background (a touch of the text when it
        // has none, or one that nearly matches the pane), lifted to 1.4:1.
        const QColor given(c.value("lighter_background"));
        const QColor lifted = given.isValid() && qAbs(luminance(given) - luminance(bg)) > 0.004 ? given : mix(bg, fg, 0.08);
        folderFill = ensureContrast(lifted, bg, 1.4);
    }

    mono = QFontDatabase::systemFont(QFontDatabase::FixedFont).family();
    const QStringList fams = QFontDatabase::families();
    for (const QString &f : fams)
        if (f.contains("Nerd Font") && !f.contains("Propo")) {
            nerd = f;
            if (f.contains("Mono")) break;
        }
}

Theme::Font Theme::omarchyFont()
{
    Font out;
    const QString config = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation);
    // <match><test …><string>monospace</string></test>
    //        <edit name="family" …><string>JetBrainsMono Nerd Font</string>
    QFile conf(config + "/fontconfig/fonts.conf");
    if (conf.open(QIODevice::ReadOnly)) {
        const QString xml = QString::fromUtf8(conf.readAll());
        static const QRegularExpression re(R"(<string>\s*monospace\s*</string>.*?<edit[^>]*name="family"[^>]*>\s*<string>([^<]+)</string>)",
                                           QRegularExpression::DotMatchesEverythingOption);
        if (const auto m = re.match(xml); m.hasMatch()) out.family = m.captured(1).trimmed();
    }
    if (out.family.isEmpty()) out.family = QFontInfo(QFont("monospace")).family();
    QFile shell(config + "/omarchy/shell.toml");
    if (shell.open(QIODevice::ReadOnly)) {
        bool inFont = false;
        QTextStream in(&shell);
        while (!in.atEnd()) {
            const QString line = in.readLine().trimmed();
            if (line.startsWith('[')) inFont = line == "[font]";
            else if (inFont && line.startsWith("base-size")) out.pt = line.section('=', 1).trimmed().toDouble();
        }
    }
    return out;
}

void Theme::applyToApp() const
{
    static const QFont initial = QApplication::font();   // Qt's, or the gtk3 plugin's
    // The platform theme also gives some widget classes a font of their own
    // (item views, menus, labels…: "Adwaita Sans" from the desktop portal);
    // those win over the application font, so Omarchy's must reach them too.
    static const char *const classes[] = {"QAbstractItemView", "QListView", "QHeaderView", "QMenu", "QMenuBar", "QLabel", "QTipLabel",
                                          "QStatusBar", "QPushButton", "QCheckBox", "QRadioButton", "QToolButton", "QComboMenuItem",
                                          "QComboLineEdit", "QMessageBox", "QDockWidgetTitle"};
    static const QHash<QByteArray, QFont> classInitial = [] {
        QHash<QByteArray, QFont> h;
        for (const char *c : classes) h.insert(c, QApplication::font(c));
        return h;
    }();
    QFont font = initial;
    if (ownDesktopSettings) {
        // "Adwaita Sans 11": the family, then the size in points, as GTK has it.
        const QString name = desktopSetting("font-name");
        const int cut = name.lastIndexOf(' ');
        bool ok = false;
        const double pt = cut > 0 ? name.mid(cut + 1).toDouble(&ok) : 0;
        if (ok && pt > 0) {
            font = QFont(name.left(cut));
            font.setPointSizeF(pt);
        }
        if (desktopSetting("cursor-blink") == "false") QApplication::setCursorFlashTime(0);
        else if (const int ms = desktopSetting("cursor-blink-time").toInt(); ms > 0) QApplication::setCursorFlashTime(ms);
    }
    const bool omarchy = Settings::get().uiFont == 1;   // like Files
    if (omarchy) {
        const Font o = omarchyFont();
        if (!o.family.isEmpty()) font.setFamily(o.family);
        if (o.pt > 0) font.setPointSizeF(o.pt);
    }
    if (QApplication::font() != font) QApplication::setFont(font);
    for (const char *c : classes) {
        QFont cf = classInitial.value(c);
        if (omarchy) {
            cf.setFamily(font.family());
            cf.setPointSizeF(font.pointSizeF());
        }
        if (QApplication::font(c) != cf) QApplication::setFont(cf, c);
    }
    QPalette pal;
    pal.setColor(QPalette::Window, bgDark);
    pal.setColor(QPalette::WindowText, fg);
    pal.setColor(QPalette::Base, bg);
    pal.setColor(QPalette::AlternateBase, bgLight);
    pal.setColor(QPalette::Text, fg);
    pal.setColor(QPalette::Button, bgLight);
    pal.setColor(QPalette::ButtonText, fg);
    pal.setColor(QPalette::Highlight, accent);
    pal.setColor(QPalette::HighlightedText, bg);
    pal.setColor(QPalette::PlaceholderText, fgDim);
    pal.setColor(QPalette::ToolTipBase, bgLight);
    pal.setColor(QPalette::ToolTipText, fg);
    pal.setColor(QPalette::Link, accent);
    pal.setColor(QPalette::Disabled, QPalette::WindowText, fgDim);
    pal.setColor(QPalette::Disabled, QPalette::ButtonText, fgDim);
    QApplication::setPalette(pal);
    qApp->setStyleSheet(styleSheet());
}

QString Theme::styleSheet() const
{
    auto n = [](const QColor &c) { return c.name(QColor::HexArgb); };
    QColor hover = bgLight.lighter(dark ? 125 : 95);
    const QColor accentText = contrast(bg, accent) >= contrast(fg, accent) ? bg : fg;   // light themes too
    QString s = R"(
QWidget { background: %BGD%; color: %FG%; }
QToolTip { background: %BGL%; color: %FG%; border: 1px solid %MUTED%; padding: 4px; }
QLineEdit, QPlainTextEdit, QSpinBox, QComboBox {
  background: %BG%; border: 1px solid %MUTED%; border-radius: %R%px; padding: 4px 7px;
  selection-background-color: %SEL%; selection-color: %FG%;
}
QLineEdit:focus, QSpinBox:focus, QComboBox:focus { border-color: %ACC%; }
/* classic drop-down: maxVisibleItems rows and a scroll bar. Fusion would lay
   every item over the combo at once, taller than the screen and unscrollable
   under Wayland (the 20+ icon themes in Ajustes). */
QComboBox { combobox-popup: 0; }
QComboBox::drop-down { border: none; width: 18px; }
QComboBox QAbstractItemView { background: %BGL%; border: 1px solid %MUTED%; selection-background-color: %SEL%; }
QPushButton, QToolButton { background: transparent; border: 1px solid transparent; border-radius: %RS%px; padding: 4px 8px; }
QPushButton { background: %BGL%; }
QPushButton:hover, QToolButton:hover { background: %HOVER%; }
QPushButton:pressed, QToolButton:pressed, QToolButton:checked { background: %SEL%; }
QPushButton:default, QPushButton[role="primary"] { background: %ACC%; color: %ACCT%; font-weight: bold; }
QToolButton::menu-indicator { image: none; width: 0; }
QToolButton[role="logo"] { background: transparent; font-weight: bold; padding: 2px 8px 2px 4px; }
QToolButton[role="logo"]:hover, QToolButton[role="logo"]:pressed { background: %HOVER%; }
QToolButton[role="crumb"] { padding: 3px 5px; }
QToolButton[role="crumb"]:checked { background: transparent; color: %ACC%; font-weight: bold; }
QAbstractItemView {
  background: %BG%; border: none; outline: none;
  selection-background-color: %SELA%; selection-color: %FG%; alternate-background-color: %ALT%;
}
QAbstractItemView::item { border-radius: %RS%px; padding: 1px; }
QAbstractItemView::item:hover { background: %HOVERA%; }
QAbstractItemView::item:selected { background: %SELA%; color: %FG%; }
QAbstractItemView::item:selected:!active { background: %SELI%; }
QHeaderView::section { background: %BG%; color: %DIM%; border: none; border-bottom: 1px solid %MUTED%; padding: 4px 6px; }
QTabBar { font-family: "%UIFONT%"; }
QTabBar::tab { background: %BGL%; color: %DIM%; padding: 5px 12px; margin: 4px 2px; border-radius: %R%px; min-width: 70px; }
QTabBar::tab:first { margin-left: 6px; }
QTabBar::tab:selected { background: %ACC%; color: %ACCT%; font-weight: bold; }
QTabBar::tab:hover:!selected { background: %HOVER%; color: %FG%; }
QToolButton[role="tabClose"] { background: transparent; border: none; padding: 0; color: %ACCT%; font-weight: bold; }
QToolButton[role="tabClose"]:hover { background: transparent; color: %BGD%; }
QTabWidget::pane { border: none; }
QSplitter::handle { background: %BGD%; }
QScrollBar:vertical { background: transparent; width: 6px; margin: 1px; }
QScrollBar::handle:vertical { background: %MUTED%; border-radius: 1px; min-height: 28px; }
QScrollBar:horizontal { background: transparent; height: 6px; margin: 1px; }
QScrollBar::handle:horizontal { background: %MUTED%; border-radius: 1px; min-width: 28px; }
QScrollBar::add-line, QScrollBar::sub-line { width: 0; height: 0; }
QScrollBar::add-page, QScrollBar::sub-page { background: transparent; }
QMenu { background: %BGL%; border: 1px solid %MUTED%; padding: 4px; }
QMenu::item { padding: 5px 22px 5px 10px; border-radius: %RS%px; }
QMenu::item:selected { background: %SEL%; }
QMenu::separator { height: 1px; background: %MUTED%; margin: 4px 6px; }
QMenu::icon { padding-left: 6px; }
QLabel[role="dim"] { color: %DIM%; }
QLabel[role="section"] { color: %DIM%; font-weight: bold; }
QFrame[role="pane"] { border: none; }
QFrame[role="pane"][split="true"] { background: %BG%; border: 2px solid %MUTED%; border-radius: %R%px; }
QFrame[role="pane"][split="true"][active="true"] { border-color: %ACC%; }
QWidget#paneTitle { background: %BG%; }
QWidget#paneTitle[active="true"] QLabel { color: %ACC%; }
QWidget#pathBar { background: %BG%; border: 1px solid %MUTED%; border-radius: %R%px; }
QWidget#pathBar QLineEdit { border: none; background: transparent; padding: 2px 4px; }
QWidget#pathBar QStackedWidget, QWidget#pathBar QStackedWidget > QWidget { background: transparent; }
QFrame#toolGroup { background: %BG%; border: 1px solid %MUTED%; border-radius: %R%px; }
QFrame#toolGroup QToolButton { border-radius: 0; border: none; }
QSplitter#panes::handle { background: transparent; }
QStatusBar { color: %DIM%; border-top: 1px solid %MUTED%; }
QFrame#headerBar, QFrame#tabRow { border: none; border-bottom: 1px solid %MUTED%; }
QFrame#jobsBar { border: none; border-top: 1px solid %MUTED%; }
QStatusBar QLabel { color: %DIM%; }
QCheckBox::indicator { width: 14px; height: 14px; border: 1px solid %MUTED%; border-radius: 2px; background: %BG%; }
QCheckBox::indicator:checked { background: %ACC%; border-color: %ACC%; }
QProgressBar { background: %BG%; border: none; border-radius: 1px; height: 6px; text-align: center; }
QProgressBar::chunk { background: %ACC%; border-radius: 1px; }
QPushButton[role="pageTab"] { background: %BGL%; padding: 7px 14px; border-radius: %R%px; }
QPushButton[role="pageTab"]:hover:!checked { background: %HOVER%; }
QPushButton[role="pageTab"]:checked { background: %ACC%; color: %ACCT%; font-weight: bold; }
QPushButton[role="outline"] { background: transparent; border: 1px solid %ACC%; color: %ACC%; font-weight: bold; padding: 7px 28px; border-radius: %R%px; }
QPushButton[role="outline"]:hover { background: %SELA%; }
QFrame#rule { background: %MUTED%; max-height: 1px; min-height: 1px; border: none; }
)";
    QColor selA = accent;
    selA.setAlpha(70);
    QColor selI = accent;
    selI.setAlpha(40);
    QColor hovA = fg;
    hovA.setAlpha(18);
    QColor alt = bgLight;
    alt.setAlpha(60);
    // Ajustes → Apariencia → Separación entre módulos: each band of the window
    // a rounded card on the darker window, a gap between them, as in Sonata.
    // (The window sets the margins, see MainWindow::applyModuleGap.)
    if (Settings::get().moduleGap == 1)
        s += R"(
QFrame#headerBar, QFrame#tabRow, QFrame#jobsBar, QFrame#termBox, QTreeView#sidebar {
  background: %BG%; border: 1px solid %MUTED%; border-radius: %R%px;
}
QFrame#tabRow QTabBar { background: transparent; }
QFrame#toolGroup, QWidget#pathBar { background: %BGD%; }
QFrame[role="pane"] { background: %BG%; border: 1px solid %MUTED%; border-radius: %R%px; }
QFrame[role="pane"][split="true"] { border: 2px solid %MUTED%; }
QFrame[role="pane"][split="true"][active="true"] { border-color: %ACC%; }
QStatusBar { border-top: none; }
)";
    s.replace("%BGD%", n(bgDark)).replace("%BGL%", n(bgLight)).replace("%BG%", n(bg));
    s.replace("%FG%", n(fg)).replace("%DIM%", n(fgDim)).replace("%MUTED%", n(muted));
    s.replace("%SELA%", n(selA)).replace("%SELI%", n(selI)).replace("%SEL%", n(selection));
    s.replace("%ACCT%", n(accentText)).replace("%ACC%", n(accent));
    s.replace("%UIFONT%", QApplication::font().family());
    // corners: Ajustes → Apariencia → Redondez (0 square … 16); small things
    // (buttons, rows) round a little less so they do not turn into pills
    const int r = std::clamp(Settings::get().cornerRadius, 0, 16);
    s.replace("%RS%", QString::number(std::min(r, 4))).replace("%R%", QString::number(r));
    s.replace("%HOVERA%", n(hovA)).replace("%HOVER%", n(hover)).replace("%ALT%", n(alt));
    return s;
}
