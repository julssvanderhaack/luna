// Luna as the desktop's file chooser: `luna --chooser` answers the portal's
// org.freedesktop.impl.portal.FileChooser (OpenFile, SaveFile, SaveFiles),
// so the "Open…" and "Save…" dialogs of other apps are Luna, as Files does
// with its folio-chooser. xdg-desktop-portal starts it through D-Bus when an
// app asks and it quits a while after the last dialog closes.
#pragma once
#include <QDBusArgument>
#include <QDBusContext>
#include <QDBusObjectPath>
#include <QDialog>
#include <QList>
#include <QVariantMap>

class QComboBox;
class QLineEdit;
class QPushButton;
class QToolButton;
class Pane;
class PathBar;
class Sidebar;

namespace Chooser {
// One of the asking app's filters: (name, [(0 glob | 1 MIME type, pattern)])
struct Rule {
    uint type = 0;
    QString pattern;
};
struct Filter {
    QString name;
    QList<Rule> rules;
};
void registerTypes();
int runService();   // registers on the session bus and runs the event loop

// Whether this user's portal setup sends file chooser requests to Luna, and
// switching it (Ajustes). setEnabled returns an error to show, or empty.
bool isEnabled();
bool isInstalled();   // the .portal file xdg-desktop-portal reads (in /usr/share)
QString setEnabled(bool on, bool restartPortal = true);   // restarts xdg-desktop-portal to apply it
QString portalsConf();   // ~/.config/xdg-desktop-portal/<desktop>-portals.conf
}
Q_DECLARE_METATYPE(Chooser::Rule)
Q_DECLARE_METATYPE(Chooser::Filter)
QDBusArgument &operator<<(QDBusArgument &a, const Chooser::Rule &r);
const QDBusArgument &operator>>(const QDBusArgument &a, Chooser::Rule &r);
QDBusArgument &operator<<(QDBusArgument &a, const Chooser::Filter &f);
const QDBusArgument &operator>>(const QDBusArgument &a, Chooser::Filter &f);

class ChooserDialog : public QDialog {
    Q_OBJECT
public:
    enum Kind { Open, Save, SaveFiles };
    ChooserDialog(Kind kind, const QString &title, const QVariantMap &options, QWidget *parent = nullptr);
    QStringList uris() const { return m_uris; }
    int filterIndex() const;
    QList<Chooser::Filter> filters() const { return m_filters; }

    void accept() override;

private:
    void goTo(const QString &path);
    void applyFilter();
    void updateButtons();
    Kind m_kind;
    bool m_multiple = false, m_directory = false;
    QStringList m_saveNames;   // SaveFiles: the names to write in the chosen folder
    QList<Chooser::Filter> m_filters;
    QStringList m_uris;
    Pane *m_pane;
    Sidebar *m_sidebar;
    PathBar *m_pathbar;
    QToolButton *m_back, *m_forward, *m_up;
    QLineEdit *m_name = nullptr;
    QComboBox *m_filter = nullptr;
    QPushButton *m_ok;
};

class ChooserPortal : public QObject, protected QDBusContext {
    Q_OBJECT
    Q_CLASSINFO("D-Bus Interface", "org.freedesktop.impl.portal.FileChooser")
public:
    explicit ChooserPortal(QObject *parent = nullptr);
    int openDialogs() const { return m_open; }

public slots:
    uint OpenFile(const QDBusObjectPath &handle, const QString &app_id, const QString &parent_window, const QString &title,
                  const QVariantMap &options, QVariantMap &results);
    uint SaveFile(const QDBusObjectPath &handle, const QString &app_id, const QString &parent_window, const QString &title,
                  const QVariantMap &options, QVariantMap &results);
    uint SaveFiles(const QDBusObjectPath &handle, const QString &app_id, const QString &parent_window, const QString &title,
                   const QVariantMap &options, QVariantMap &results);

signals:
    void idle();

private:
    void ask(ChooserDialog::Kind kind, const QDBusObjectPath &handle, const QString &title, const QVariantMap &options);
    int m_open = 0;
};
