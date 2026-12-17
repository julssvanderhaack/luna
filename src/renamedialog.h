// Batch rename (F2 on several items): find and replace (plain or regular
// expression), a template with a counter and the date, text added at either
// end, or a change of case; with a preview of every new name and its
// conflicts before anything is renamed.
#pragma once
#include <QDateTime>
#include <QDialog>
#include <QList>
#include <QPair>
#include <QStringList>

namespace BatchRename {
struct Rule {
    enum Mode { Replace, Template, Add, Case };
    Mode mode = Replace;
    QString find, replace;
    bool regex = false, caseSensitive = false;
    QString pattern = QStringLiteral("{nombre}");   // {nombre} {n} {fecha}
    int start = 1, digits = 0;                     // digits 0: as many as the last number needs
    QString prefix, suffix;
    enum CaseMode { Lower, Upper, Title, Sentence };
    CaseMode caseMode = Lower;
    bool keepExtension = true;
};
// The new names for `names` (file names, no folders), in the same order;
// `dates` give {fecha}. Numbering follows the order given.
QStringList apply(const Rule &rule, const QStringList &names, const QList<QDateTime> &dates);
// Why a new name can't be used, or empty: empty, has '/', twice in the batch,
// or taken by a file that is not itself being renamed away.
QString problem(const QString &dir, const QString &newName, const QStringList &allNew, const QStringList &oldNames);
// Renames through temporary names, so swaps (a→b, b→a) work. Returns what
// was renamed (old path → new path); *errors gets the names that failed.
QList<QPair<QString, QString>> run(const QStringList &paths, const QStringList &newNames, QStringList *errors);
}

class QCheckBox;
class QComboBox;
class QLineEdit;
class QPushButton;
class QSpinBox;
class QStackedWidget;
class QTreeWidget;

class RenameDialog : public QDialog {
    Q_OBJECT
public:
    RenameDialog(const QStringList &paths, QWidget *parent = nullptr);
    QList<QPair<QString, QString>> renamed() const { return m_renamed; }
    QStringList errors() const { return m_errors; }

private:
    void updatePreview();
    BatchRename::Rule rule() const;
    QStringList orderedPaths() const;

    QStringList m_paths;
    QComboBox *m_mode, *m_order, *m_case;
    QStackedWidget *m_pages;
    QLineEdit *m_find, *m_replace, *m_pattern, *m_prefix, *m_suffix;
    QCheckBox *m_regex, *m_caseSensitive, *m_keepExt;
    QSpinBox *m_start, *m_digits;
    QTreeWidget *m_preview;
    QPushButton *m_ok;
    QList<QPair<QString, QString>> m_renamed;
    QStringList m_errors;
};
