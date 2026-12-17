// "Comparar con el otro panel" (split view): what is only on one side, what
// is newer on which, through every subfolder; and copying the missing or
// newer files across, one way or both.
#pragma once
#include <QDialog>
#include <QList>
#include <atomic>
#include <memory>

namespace Compare {
enum State { OnlyA, OnlyB, NewerA, NewerB, Differs, Same };
struct Item {
    QString rel;   // path below the two folders
    bool dir = false;
    State state = Same;
    qint64 sizeA = -1, sizeB = -1, mtimeA = 0, mtimeB = 0;   // seconds
};
// Blocks: call it off the GUI thread. A folder on one side only is one item
// (not its contents); files differing in size but not in date are Differs.
QList<Item> run(const QString &a, const QString &b, bool hidden, const std::atomic<bool> &cancel);
}

class QCheckBox;
class QLabel;
class QPushButton;
class QTreeWidget;

class CompareDialog : public QDialog {
    Q_OBJECT
public:
    CompareDialog(const QString &a, const QString &b, QWidget *parent = nullptr);
    ~CompareDialog() override;

private:
    void start();
    void fill(const QList<Compare::Item> &items);
    void copy(bool toB, bool toA);
    void updateButtons();

    QString m_a, m_b, m_nameA, m_nameB;
    QList<Compare::Item> m_items;
    QLabel *m_status;
    QCheckBox *m_hidden, *m_same;
    QTreeWidget *m_tree;
    QPushButton *m_toB, *m_toA, *m_both, *m_again;
    std::shared_ptr<std::atomic<bool>> m_cancel;
    int m_running = 0;   // copy jobs not finished yet
};
