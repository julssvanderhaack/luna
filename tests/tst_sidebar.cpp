// The sidebar in a narrow window (half of a 1280 px screen): shown by
// default, hidden only when Ajustes asks for it, and F9-style toggling then
// shows it just for now.
#include "fsmodel.h"
#include "mainwindow.h"
#include "settings.h"
#include "sidebar.h"
#include "pathbar.h"
#include <QApplication>
#include <QDir>
#include <QTest>
#include <QToolButton>

namespace {
bool sidebarShown(MainWindow &w)
{
    auto *s = w.findChild<Sidebar *>();
    return s && s->isVisible();
}

// the status-bar button that toggles the sidebar (tooltip "Barra lateral (F9)")
QToolButton *sidebarButton(MainWindow &w)
{
    for (auto *b : w.findChildren<QToolButton *>())
        if (b->toolTip().contains("F9") && b->isCheckable()) return b;
    return nullptr;
}
} // namespace

class TestSidebar : public QObject {
    Q_OBJECT
private slots:
    void defaultIsOff() { QCOMPARE(Settings().sidebarAutoHide, false); }

    void narrowWindowKeepsSidebarByDefault()
    {
        Settings::get().sidebarVisible = true;
        Settings::get().sidebarAutoHide = false;
        MainWindow w({QDir::homePath()});
        w.resize(636, 780);
        w.show();
        QVERIFY(QTest::qWaitForWindowExposed(&w));
        QTRY_VERIFY(sidebarShown(w));
        // fits a half-screen tile: offscreen grows the window past its
        // minimum size, Hyprland would clip the content instead
        QVERIFY2(w.centralWidget()->minimumSizeHint().width() <= 636,
                 qPrintable(QString::number(w.centralWidget()->minimumSizeHint().width())));

        // "Mostrar la barra lateral" still rules at any width
        Settings::get().sidebarVisible = false;
        Settings::get().changed();
        QTRY_VERIFY(!sidebarShown(w));
        Settings::get().sidebarVisible = true;
        Settings::get().changed();
        QTRY_VERIFY(sidebarShown(w));
        // the header is part of the window even without a saved toolbar
        // layout (it once stayed parentless: leaked, never shown)
        QVERIFY(w.findChild<PathBar *>());
    }

    void autoHideHidesItInNarrowWindows()
    {
        Settings::get().sidebarVisible = true;
        Settings::get().sidebarAutoHide = true;
        MainWindow w({QDir::homePath()});
        w.resize(636, 780);
        w.show();
        QVERIFY(QTest::qWaitForWindowExposed(&w));
        QTRY_VERIFY(!sidebarShown(w));

        // the button shows it just for now, without touching the setting
        QToolButton *b = sidebarButton(w);
        QVERIFY(b);
        b->click();
        QTRY_VERIFY(sidebarShown(w));
        QVERIFY(Settings::get().sidebarVisible);

        // wide again: back to the setting
        w.resize(1200, 780);
        QTRY_VERIFY(sidebarShown(w));

        // turning the option off while narrow brings the sidebar back
        w.resize(636, 780);
        QTRY_VERIFY(!sidebarShown(w));
        Settings::get().sidebarAutoHide = false;
        Settings::get().changed();
        QTRY_VERIFY(sidebarShown(w));
    }

    // nothing of a closed window may stay behind as a loose top-level widget
    void cleanup()
    {
        QCoreApplication::sendPostedEvents(nullptr, QEvent::DeferredDelete);
        QStringList loose;
        for (QWidget *x : QApplication::topLevelWidgets()) loose << x->metaObject()->className();
        QVERIFY2(loose.isEmpty(), qPrintable(loose.join(", ")));
    }

    void cleanupTestCase() { FsModel::shutdown(); }
};

int main(int argc, char **argv)
{
    // no session bus: no gvfsd, no polkit dialog
    qputenv("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent/luna-test-bus");
    qputenv("GIO_USE_VFS", "local");
    QApplication app(argc, argv);
    TestSidebar t;
    return QTest::qExec(&t, argc, argv);
}
#include "tst_sidebar.moc"
