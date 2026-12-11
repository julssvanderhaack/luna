// Long drop-down lists (the 20+ icon themes in Ajustes) must scroll. Fusion
// opens a combo box as a list laid over it with every item at once, taller
// than the screen and impossible to scroll under Wayland; Luna's style sheet
// asks for the classic drop-down, a few rows with a scroll bar.
#include "theme.h"
#include <QApplication>
#include <QComboBox>
#include <QListView>
#include <QScrollBar>
#include <QStyleFactory>
#include <QTest>

class TestCombo : public QObject {
    Q_OBJECT
private slots:
    void initTestCase()
    {
        qApp->setStyle(QStyleFactory::create("Fusion"));
        qApp->setStyleSheet(Theme::get().styleSheet());
    }

    void longListScrolls()
    {
        QComboBox c;
        for (int i = 0; i < 25; ++i) c.addItem(QString("Tema %1").arg(i));
        c.setCurrentIndex(12);
        c.show();
        QVERIFY(QTest::qWaitForWindowExposed(&c));
        c.showPopup();
        QWidget *popup = c.view()->window();
        QTRY_VERIFY(popup->isVisible());

        const int row = c.view()->sizeHintForRow(0);
        QVERIFY(row > 0);
        QVERIFY2(c.view()->viewport()->height() < 25 * row,
                 qPrintable(QString("popup %1 px for 25 rows of %2 px").arg(c.view()->viewport()->height()).arg(row)));
        QVERIFY(c.view()->verticalScrollBar()->isVisible());
        QVERIFY(c.view()->verticalScrollBar()->maximum() > 0);
        c.hidePopup();
    }
};

QTEST_MAIN(TestCombo)
#include "tst_combo.moc"
