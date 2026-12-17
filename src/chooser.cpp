#include "chooser.h"
#include "i18n.h"
#include "icons.h"
#include "pane.h"
#include "pathbar.h"
#include "settings.h"
#include "sidebar.h"
#include <QApplication>
#include <QComboBox>
#include <QCoreApplication>
#include <QDBusConnection>
#include <QDBusConnectionInterface>
#include <QDBusMessage>
#include <QDBusMetaType>
#include <QDialogButtonBox>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QHBoxLayout>
#include <QLabel>
#include <QLineEdit>
#include <QMessageBox>
#include <QPointer>
#include <QProcess>
#include <QPushButton>
#include <QSaveFile>
#include <QSplitter>
#include <QStandardPaths>
#include <QTemporaryFile>
#include <QTimer>
#include <QToolButton>
#include <QUrl>
#include <QVBoxLayout>

QDBusArgument &operator<<(QDBusArgument &a, const Chooser::Rule &r)
{
    a.beginStructure();
    a << r.type << r.pattern;
    a.endStructure();
    return a;
}
const QDBusArgument &operator>>(const QDBusArgument &a, Chooser::Rule &r)
{
    a.beginStructure();
    a >> r.type >> r.pattern;
    a.endStructure();
    return a;
}
QDBusArgument &operator<<(QDBusArgument &a, const Chooser::Filter &f)
{
    a.beginStructure();
    a << f.name << f.rules;
    a.endStructure();
    return a;
}
const QDBusArgument &operator>>(const QDBusArgument &a, Chooser::Filter &f)
{
    a.beginStructure();
    a >> f.name >> f.rules;
    a.endStructure();
    return a;
}

namespace {
const char *kService = "org.freedesktop.impl.portal.desktop.luna";
const char *kObject = "/org/freedesktop/portal/desktop";
const char *kKey = "org.freedesktop.impl.portal.FileChooser";
constexpr int kIdleMs = 2 * 60 * 1000;

// A path the portal gives as bytes (ay), with its closing zero.
QString bytesPath(const QVariant &v)
{
    QByteArray b = v.toByteArray();
    while (b.endsWith('\0')) b.chop(1);
    return QFile::decodeName(b);
}

QToolButton *navButton(QWidget *parent, const QString &glyph, const QString &tip)
{
    auto *b = new QToolButton(parent);
    b->setIcon(Icons::get().ui(glyph));
    b->setIconSize(QSize(20, 20));
    b->setToolTip(tip);
    b->setAutoRaise(true);
    b->setFocusPolicy(Qt::NoFocus);
    b->setFixedSize(38, 36);
    return b;
}

// Request.Close at the request's handle: the app gave up waiting.
class Request : public QObject {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.impl.portal.Request")
public:
    Request(const QString &path, QDialog *dialog) : QObject(dialog), m_path(path), m_dialog(dialog)
    {
        QDBusConnection::sessionBus().registerObject(m_path, this, QDBusConnection::ExportAllSlots);
    }
    ~Request() override { QDBusConnection::sessionBus().unregisterObject(m_path); }

public slots:
    void Close()
    {
        if (m_dialog) m_dialog->reject();
    }

private:
    QString m_path;
    QPointer<QDialog> m_dialog;
};

QString desktopName()
{
    const QString d = qEnvironmentVariable("XDG_CURRENT_DESKTOP").section(':', 0, 0).toLower();
    return d.isEmpty() ? QString("hyprland") : d;
}

// The value list in "key=a;b;c" lines of the [preferred] section.
QStringList splitList(const QString &v)
{
    QStringList out;
    for (const QString &s : v.split(';', Qt::SkipEmptyParts)) out << s.trimmed();
    return out;
}

QString fileChooserLine(const QStringList &lines)
{
    bool preferred = false;
    for (const QString &raw : lines) {
        const QString l = raw.trimmed();
        if (l.startsWith('[')) preferred = l == "[preferred]";
        else if (preferred && l.section('=', 0, 0).trimmed() == kKey) return l.section('=', 1);
    }
    return {};
}

QString serviceFile()
{
    return QStandardPaths::writableLocation(QStandardPaths::GenericDataLocation) + "/dbus-1/services/" + kService + ".service";
}
}

namespace Chooser {
void registerTypes()
{
    qDBusRegisterMetaType<Rule>();
    qDBusRegisterMetaType<QList<Rule>>();
    qDBusRegisterMetaType<Filter>();
    qDBusRegisterMetaType<QList<Filter>>();
}

QString portalsConf()
{
    const QString dir = QStandardPaths::writableLocation(QStandardPaths::GenericConfigLocation) + "/xdg-desktop-portal/";
    const QString own = dir + desktopName() + "-portals.conf";
    if (QFileInfo::exists(own) || !QFileInfo::exists(dir + "portals.conf")) return own;
    return dir + "portals.conf";
}

bool isInstalled()
{
    const QString dir = qEnvironmentVariable("XDG_DESKTOP_PORTAL_DIR", "/usr/share/xdg-desktop-portal/portals");
    return QFileInfo::exists(dir + "/luna.portal");
}

bool isEnabled()
{
    QFile f(portalsConf());
    if (!f.open(QIODevice::ReadOnly)) return false;
    const QStringList list = splitList(fileChooserLine(QString::fromUtf8(f.readAll()).split('\n')));
    return !list.isEmpty() && list.first() == "luna";
}

QString setEnabled(bool on, bool restartPortal)
{
    if (on && !isInstalled()) {
        // xdg-desktop-portal reads .portal files only from /usr/share: put
        // ours there once, asking for the password through polkit.
        QTemporaryFile tmp;
        if (!tmp.open()) return i18n("No se pudo preparar el archivo del portal.");
        tmp.write(QByteArray("[portal]\nDBusName=") + kService + "\nInterfaces=" + kKey + ";\n");
        tmp.flush();
        QProcess p;
        p.start("pkexec", {"install", "-Dm644", tmp.fileName(), "/usr/share/xdg-desktop-portal/portals/luna.portal"});
        if (!p.waitForFinished(5 * 60 * 1000) || p.exitCode() != 0)
            return i18n("No se instaló el archivo del portal (hace falta la contraseña de administrador).");
    }
    if (on) {
        QDir().mkpath(QFileInfo(serviceFile()).absolutePath());
        QSaveFile s(serviceFile());
        if (!s.open(QIODevice::WriteOnly)) return i18n("No se pudo escribir %1.").arg(serviceFile());
        s.write(QByteArray("[D-BUS Service]\nName=") + kService + "\nExec=" + QFile::encodeName(QCoreApplication::applicationFilePath())
                + " --chooser\n");
        if (!s.commit()) return i18n("No se pudo escribir %1.").arg(serviceFile());
    }

    // The desktop's choice of portals: put luna first for file choosers
    // (or take it out), leaving every other line as it was.
    const QString conf = portalsConf();
    QStringList lines;
    QFile f(conf);
    if (f.open(QIODevice::ReadOnly)) lines = QString::fromUtf8(f.readAll()).split('\n');
    else {
        QFile sys("/usr/share/xdg-desktop-portal/" + QFileInfo(conf).fileName());   // the system's, which ours replaces
        if (sys.open(QIODevice::ReadOnly)) lines = QString::fromUtf8(sys.readAll()).split('\n');
    }
    f.close();
    while (!lines.isEmpty() && lines.last().trimmed().isEmpty()) lines.removeLast();
    QStringList list = splitList(fileChooserLine(lines));
    list.removeAll("luna");
    if (on) list.prepend("luna");
    const QString newLine = list.isEmpty() ? QString() : QString(kKey) + '=' + list.join(';');
    int section = -1, end = lines.size(), at = -1;
    for (int i = 0; i < lines.size(); ++i) {
        const QString l = lines[i].trimmed();
        if (l.startsWith('[')) {
            if (section >= 0 && end == lines.size()) end = i;
            if (l == "[preferred]") section = i;
        } else if (section >= 0 && end == lines.size() && l.section('=', 0, 0).trimmed() == kKey) at = i;
    }
    if (at >= 0) {
        if (newLine.isEmpty()) lines.removeAt(at);
        else lines[at] = newLine;
    } else if (!newLine.isEmpty()) {
        if (section < 0) {
            lines << "[preferred]" << newLine;
        } else {
            while (end > section + 1 && lines[end - 1].trimmed().isEmpty()) --end;
            lines.insert(end, newLine);
        }
    }
    QDir().mkpath(QFileInfo(conf).absolutePath());
    QSaveFile out(conf);
    if (!out.open(QIODevice::WriteOnly)) return i18n("No se pudo escribir %1.").arg(conf);
    out.write((lines.join('\n') + '\n').toUtf8());
    if (!out.commit()) return i18n("No se pudo escribir %1.").arg(conf);

    if (restartPortal) QProcess::startDetached("systemctl", {"--user", "restart", "xdg-desktop-portal.service"});
    return {};
}

int runService()
{
    registerTypes();
    QApplication::setQuitOnLastWindowClosed(false);
    QDBusConnection bus = QDBusConnection::sessionBus();
    auto *portal = new ChooserPortal(qApp);
    if (!bus.registerObject(kObject, portal, QDBusConnection::ExportAllSlots)) {
        qWarning("luna --chooser: could not register %s", kObject);
        return 1;
    }
    if (!bus.registerService(kService)) {
        qWarning("luna --chooser: %s is taken", kService);
        return 1;
    }
    auto *quit = new QTimer(qApp);
    quit->setSingleShot(true);
    quit->setInterval(kIdleMs);
    QObject::connect(quit, &QTimer::timeout, qApp, [portal] {
        if (!portal->openDialogs()) qApp->quit();
    });
    QObject::connect(portal, &ChooserPortal::idle, quit, qOverload<>(&QTimer::start));
    quit->start();
    return qApp->exec();
}
}

ChooserDialog::ChooserDialog(Kind kind, const QString &title, const QVariantMap &options, QWidget *parent)
    : QDialog(parent), m_kind(kind)
{
    setWindowTitle(!title.isEmpty() ? title : kind == Open ? i18n("Abrir") : i18n("Guardar"));
    m_multiple = kind == Open && options.value("multiple").toBool();
    m_directory = kind == Open && options.value("directory").toBool();
    if (kind != SaveFiles) m_filters = qdbus_cast<QList<Chooser::Filter>>(options.value("filters"));
    if (kind == SaveFiles)
        for (const QByteArray &b : qdbus_cast<QList<QByteArray>>(options.value("files"))) m_saveNames << QFileInfo(bytesPath(b)).fileName();

    auto *top = new QHBoxLayout;
    top->setSpacing(2);
    m_back = navButton(this, "back", i18n("Atrás (Alt+←)"));
    m_forward = navButton(this, "forward", i18n("Adelante (Alt+→)"));
    m_up = navButton(this, "up", i18n("Carpeta superior (Alt+↑)"));
    m_pathbar = new PathBar(this);
    top->addWidget(m_back);
    top->addWidget(m_forward);
    top->addWidget(m_up);
    top->addWidget(m_pathbar, 1);

    auto *split = new QSplitter(Qt::Horizontal);
    split->setChildrenCollapsible(false);
    m_sidebar = new Sidebar;
    m_sidebar->setObjectName("sidebar");
    m_pane = new Pane;
    m_pane->setChooserMode(true);
    split->addWidget(m_sidebar);
    split->addWidget(m_pane);
    split->setStretchFactor(1, 1);
    split->setSizes({m_sidebar->fitWidth(), 700});

    auto *bottom = new QHBoxLayout;
    if (kind == Save) {
        bottom->addWidget(new QLabel(i18n("Nombre:")));
        m_name = new QLineEdit(this);
        m_name->setText(options.value("current_name").toString());
        bottom->addWidget(m_name, 1);
        connect(m_name, &QLineEdit::textChanged, this, &ChooserDialog::updateButtons);
    } else {
        bottom->addStretch(1);
    }
    if (!m_filters.isEmpty()) {
        m_filter = new QComboBox(this);
        for (const Chooser::Filter &f : m_filters) m_filter->addItem(f.name);
        Chooser::Filter current = qdbus_cast<Chooser::Filter>(options.value("current_filter"));
        for (int i = 0; i < m_filters.size(); ++i)
            if (m_filters[i].name == current.name) m_filter->setCurrentIndex(i);
        connect(m_filter, &QComboBox::currentIndexChanged, this, &ChooserDialog::applyFilter);
        bottom->addWidget(m_filter);
    }
    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Cancel);
    const QString acceptLabel = options.value("accept_label").toString().remove('_');
    m_ok = buttons->addButton(!acceptLabel.isEmpty() ? acceptLabel
                              : kind == Open ? (m_directory ? i18n("Elegir") : i18n("Abrir"))
                                             : i18n("Guardar"),
                              QDialogButtonBox::AcceptRole);
    m_ok->setDefault(true);
    connect(buttons, &QDialogButtonBox::accepted, this, &ChooserDialog::accept);
    connect(buttons, &QDialogButtonBox::rejected, this, &ChooserDialog::reject);
    bottom->addWidget(buttons);

    auto *lay = new QVBoxLayout(this);
    lay->setContentsMargins(8, 8, 8, 8);
    lay->addLayout(top);
    lay->addWidget(split, 1);
    lay->addLayout(bottom);

    connect(m_back, &QToolButton::clicked, m_pane, &Pane::back);
    connect(m_forward, &QToolButton::clicked, m_pane, &Pane::forward);
    connect(m_up, &QToolButton::clicked, m_pane, &Pane::up);
    connect(m_pathbar, &PathBar::navigate, this, &ChooserDialog::goTo);
    connect(m_sidebar, &Sidebar::open, this, &ChooserDialog::goTo);
    connect(m_sidebar, &Sidebar::openInNewTab, this, &ChooserDialog::goTo);
    connect(m_pane, &Pane::openInNewTab, this, &ChooserDialog::goTo);
    connect(m_pane, &Pane::openInOtherPane, this, &ChooserDialog::goTo);
    connect(m_pane, &Pane::pathChanged, this, [this](const QString &p) {
        m_pathbar->setPath(p);
        m_sidebar->setCurrentPath(p);
        updateButtons();
    });
    connect(m_pane, &Pane::historyChanged, this, &ChooserDialog::updateButtons);
    connect(m_pane, &Pane::selectionChanged, this, [this] {
        if (m_name) {   // saving: a picked file lends its name
            const QStringList sel = m_pane->selectedPaths();
            if (sel.size() == 1 && !QFileInfo(sel.first()).isDir()) m_name->setText(QFileInfo(sel.first()).fileName());
        }
        updateButtons();
    });
    connect(m_pane, &Pane::filesChosen, this, [this](const QStringList &paths) {
        if (m_kind == Save && !paths.isEmpty()) m_name->setText(QFileInfo(paths.first()).fileName());
        accept();
    });

    QString start = bytesPath(options.value("current_folder"));
    const QString file = bytesPath(options.value("current_file"));
    QStringList select;
    if (!file.isEmpty()) {
        start = QFileInfo(file).absolutePath();
        select << file;
        if (m_name && m_name->text().isEmpty()) m_name->setText(QFileInfo(file).fileName());
    }
    if (start.isEmpty() || !QFileInfo(start).isDir()) start = QDir::homePath();
    applyFilter();
    m_pane->setActive(true);
    m_pane->setPath(start, true, select);
    resize(980, 640);
    if (m_name) {
        m_name->setFocus();
        // the name without its extension, ready to type over
        const int dot = m_name->text().lastIndexOf('.');
        m_name->setSelection(0, dot > 0 ? dot : m_name->text().size());
    } else {
        m_pane->focusView();
    }
    updateButtons();
}

int ChooserDialog::filterIndex() const
{
    return m_filter ? m_filter->currentIndex() : -1;
}

void ChooserDialog::goTo(const QString &path)
{
    m_pane->setPath(path);
    m_pane->focusView();
}

void ChooserDialog::applyFilter()
{
    QStringList globs, mimes;
    if (m_filter && m_filter->currentIndex() >= 0)
        for (const Chooser::Rule &r : m_filters[m_filter->currentIndex()].rules) (r.type == 1 ? mimes : globs) << r.pattern;
    m_pane->setChooserFilter(globs, mimes, m_directory);
}

void ChooserDialog::updateButtons()
{
    m_back->setEnabled(m_pane->canBack());
    m_forward->setEnabled(m_pane->canForward());
    const bool local = QFileInfo(m_pane->path()).isDir();
    if (m_kind == Save) m_ok->setEnabled(local && !m_name->text().trimmed().isEmpty());
    else if (m_kind == SaveFiles || m_directory) m_ok->setEnabled(local || !m_pane->selectedPaths().isEmpty());
    else m_ok->setEnabled(!m_pane->selectedPaths().isEmpty());
}

void ChooserDialog::accept()
{
    const QString here = m_pane->path();
    const QStringList sel = m_pane->selectedPaths();
    QStringList paths;
    if (m_kind == Open) {
        // a single folder picked while looking for files: go into it
        if (!m_directory && sel.size() == 1 && QFileInfo(sel.first()).isDir()) {
            goTo(sel.first());
            return;
        }
        for (const QString &p : sel)
            if (QFileInfo(p).isDir() == m_directory) paths << p;
        if (m_directory && paths.isEmpty() && QFileInfo(here).isDir()) paths << here;
        if (paths.isEmpty()) return;
        if (!m_multiple) paths = paths.mid(0, 1);
    } else if (m_kind == Save) {
        const QString name = m_name->text().trimmed();
        if (name.isEmpty()) return;
        const QString target = QDir(here).absoluteFilePath(name);
        if (QFileInfo(target).isDir()) {   // a folder's name typed: go in
            goTo(target);
            m_name->clear();
            return;
        }
        if (QFileInfo::exists(target)
            && QMessageBox::question(this, i18n("Reemplazar"), i18n("Ya existe «%1». ¿Reemplazarlo?").arg(QFileInfo(target).fileName()))
                   != QMessageBox::Yes)
            return;
        paths << target;
    } else {
        QString dir = here;
        if (sel.size() == 1 && QFileInfo(sel.first()).isDir()) dir = sel.first();
        if (!QFileInfo(dir).isDir()) return;
        QStringList taken;
        for (const QString &n : m_saveNames)
            if (QFileInfo::exists(QDir(dir).absoluteFilePath(n))) taken << n;
        if (!taken.isEmpty()
            && QMessageBox::question(this, i18n("Reemplazar"), i18n("Ya existen en esa carpeta: %1. ¿Reemplazarlos?").arg(taken.join(", ")))
                   != QMessageBox::Yes)
            return;
        for (const QString &n : m_saveNames) paths << QDir(dir).absoluteFilePath(n);
    }
    for (const QString &p : paths) m_uris << QUrl::fromLocalFile(p).toString(QUrl::FullyEncoded);
    QDialog::accept();
}

ChooserPortal::ChooserPortal(QObject *parent) : QObject(parent) {}

uint ChooserPortal::OpenFile(const QDBusObjectPath &handle, const QString &, const QString &, const QString &title,
                             const QVariantMap &options, QVariantMap &)
{
    ask(ChooserDialog::Open, handle, title, options);
    return 2;
}

uint ChooserPortal::SaveFile(const QDBusObjectPath &handle, const QString &, const QString &, const QString &title,
                             const QVariantMap &options, QVariantMap &)
{
    ask(ChooserDialog::Save, handle, title, options);
    return 2;
}

uint ChooserPortal::SaveFiles(const QDBusObjectPath &handle, const QString &, const QString &, const QString &title,
                              const QVariantMap &options, QVariantMap &)
{
    ask(ChooserDialog::SaveFiles, handle, title, options);
    return 2;
}

void ChooserPortal::ask(ChooserDialog::Kind kind, const QDBusObjectPath &handle, const QString &title, const QVariantMap &options)
{
    setDelayedReply(true);   // the answer goes out when the dialog closes
    const QDBusMessage call = message();
    auto *d = new ChooserDialog(kind, title, options);
    d->setAttribute(Qt::WA_DeleteOnClose);
    new Request(handle.path(), d);
    ++m_open;
    connect(d, &QDialog::finished, this, [this, d, call](int result) {
        QVariantMap results;
        const bool ok = result == QDialog::Accepted && !d->uris().isEmpty();
        if (ok) {
            results.insert("uris", d->uris());
            if (d->filterIndex() >= 0) results.insert("current_filter", QVariant::fromValue(d->filters().at(d->filterIndex())));
        }
        QDBusConnection::sessionBus().send(call.createReply(QVariantList{QVariant::fromValue(uint(ok ? 0 : 1)), results}));
        if (--m_open == 0) emit idle();
    });
    d->show();
    d->raise();
    d->activateWindow();
}

#include "chooser.moc"
