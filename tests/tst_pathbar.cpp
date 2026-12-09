// Path bar crumbs: when the path does not fit, the start goes ("… / b / c"),
// never the folder you are in.
#include "pathbar.h"
#include <QApplication>
#include <QDir>
#include <QSignalSpy>
#include <QTest>
#include <QToolButton>

namespace {
// visible crumb texts, left to right ("" for icon-only crumbs)
QStringList crumbs(PathBar &bar)
{
    QList<QToolButton *> bs;
    for (auto *b : bar.findChildren<QToolButton *>())
        if (b->property("role").toString() == "crumb" && b->isVisible()) bs << b;
    std::sort(bs.begin(), bs.end(), [&bar](QToolButton *a, QToolButton *b) {
        return a->mapTo(&bar, QPoint()).x() < b->mapTo(&bar, QPoint()).x();
    });
    QStringList out;
    for (auto *b : bs) out << b->text();
    return out;
}

const QStringList deep = {"proyectos", "luna", "src", "android", "app", "main", "kotlin", "carpeta-final"};
QString deepPath() { return QDir::homePath() + "/" + deep.join('/'); }
} // namespace

class TestPathBar : public QObject {
    Q_OBJECT
private slots:
    void wideShowsEverything()
    {
        PathBar bar;
        bar.resize(1600, 34);
        bar.show();
        QVERIFY(QTest::qWaitForWindowExposed(&bar));
        bar.setPath(deepPath());
        QTRY_COMPARE(crumbs(bar).value(0), QString("Carpeta personal"));
        QCOMPARE(crumbs(bar).mid(1), deep);
    }

    void narrowHidesTheStart()
    {
        PathBar bar;
        bar.resize(420, 34);
        bar.show();
        QVERIFY(QTest::qWaitForWindowExposed(&bar));
        bar.setPath(deepPath());
        QTRY_COMPARE(crumbs(bar).value(0), QString::fromUtf8("…"));
        const QStringList c = crumbs(bar);
        QVERIFY2(!c.contains("Carpeta personal"), qPrintable(c.join(" / ")));
        QCOMPARE(c.last(), QString("carpeta-final"));
        // what is left is a run of the deepest folders, in order
        const QStringList kept = c.mid(1);
        QVERIFY(!kept.isEmpty());
        QCOMPARE(kept, deep.mid(deep.size() - kept.size()));

        // "…" leads to the deepest hidden folder: the parent of the first kept one
        QToolButton *dots = nullptr;
        for (auto *b : bar.findChildren<QToolButton *>())
            if (b->isVisible() && b->text() == QString::fromUtf8("…")) dots = b;
        QVERIFY(dots);
        QSignalSpy nav(&bar, &PathBar::navigate);
        dots->click();
        QCOMPARE(nav.size(), 1);
        const QStringList hidden = deep.mid(0, deep.size() - kept.size());
        QCOMPARE(nav.first().first().toString(), QDir::homePath() + "/" + hidden.join('/'));
    }
};

QTEST_MAIN(TestPathBar)
#include "tst_pathbar.moc"
