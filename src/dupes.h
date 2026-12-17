// "Buscar duplicados": files with the same contents under a folder. Sizes
// first, then a hash of the first 64 KB, then of the whole file, so only
// real candidates are read in full. The copies to throw away are ticked
// (all but the oldest of each group) and go to the trash, which can be undone.
#pragma once
#include <QDialog>
#include <QList>
#include <QStringList>
#include <atomic>
#include <functional>
#include <memory>

namespace Dupes {
struct Group {
    qint64 size = 0;
    QStringList paths;   // oldest first
};
// Blocks: call it off the GUI thread. `progress` gets the files looked at so
// far; a set `cancel` stops it (what was found so far is dropped).
QList<Group> find(const QString &root, bool hidden, qint64 minSize, const std::atomic<bool> &cancel,
                  const std::function<void(int files)> &progress = {});
}

class QCheckBox;
class QLabel;
class QPushButton;
class QSpinBox;
class QTreeWidget;
class QTreeWidgetItem;

class DupesDialog : public QDialog {
    Q_OBJECT
public:
    DupesDialog(const QString &folder, QWidget *parent = nullptr);
    ~DupesDialog() override;

signals:
    void reveal(const QString &path);   // double click: show it in its folder

private:
    void start();
    void fill(const QList<Dupes::Group> &groups);
    void updateButton();
    void markAllButOldest();
    QStringList marked() const;

    QString m_folder;
    QLabel *m_status;
    QCheckBox *m_hidden;
    QSpinBox *m_min;
    QTreeWidget *m_tree;
    QPushButton *m_trash, *m_search;
    std::shared_ptr<std::atomic<bool>> m_cancel;
    bool m_filling = false;
};
