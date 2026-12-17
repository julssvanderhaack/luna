#include "renamedialog.h"
#include "fsmodel.h"
#include "fileops.h"
#include "i18n.h"
#include "theme.h"
#include <QCheckBox>
#include <QComboBox>
#include <QDialogButtonBox>
#include <QFile>
#include <QFileInfo>
#include <QFormLayout>
#include <QHeaderView>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QSet>
#include <QSpinBox>
#include <QStackedWidget>
#include <QTreeWidget>
#include <QVBoxLayout>

namespace {
// "foto.tar.gz" splits as "foto" + ".tar.gz"; a dot file or a name without a dot has no extension.
QPair<QString, QString> split(const QString &name)
{
    static const QStringList doubles = {".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".tar.lz4"};
    for (const QString &d : doubles)
        if (name.size() > d.size() && name.endsWith(d, Qt::CaseInsensitive)) return {name.left(name.size() - d.size()), name.right(d.size())};
    const int dot = name.lastIndexOf('.');
    if (dot <= 0) return {name, QString()};
    return {name.left(dot), name.mid(dot)};
}

QString changeCase(const QString &s, BatchRename::Rule::CaseMode m)
{
    switch (m) {
    case BatchRename::Rule::Lower: return s.toLower();
    case BatchRename::Rule::Upper: return s.toUpper();
    case BatchRename::Rule::Title: {
        QString out = s.toLower();
        bool start = true;
        for (QChar &c : out) {
            if (start && c.isLetter()) c = c.toUpper();
            start = !c.isLetterOrNumber() && c != '\'';
        }
        return out;
    }
    case BatchRename::Rule::Sentence: {
        QString out = s.toLower();
        for (QChar &c : out)
            if (c.isLetter()) {
                c = c.toUpper();
                break;
            }
        return out;
    }
    }
    return s;
}
} // namespace

QStringList BatchRename::apply(const Rule &r, const QStringList &names, const QList<QDateTime> &dates)
{
    QStringList out;
    const int last = r.start + int(names.size()) - 1;
    const int digits = r.digits > 0 ? r.digits : int(QString::number(std::max(last, r.start)).size());
    QRegularExpression re;
    if (r.mode == Rule::Replace && r.regex) {
        re.setPattern(r.find);
        if (!r.caseSensitive) re.setPatternOptions(QRegularExpression::CaseInsensitiveOption);
    }
    for (int i = 0; i < names.size(); ++i) {
        const auto [base0, ext] = r.keepExtension ? split(names[i]) : QPair<QString, QString>{names[i], QString()};
        QString base = base0;
        switch (r.mode) {
        case Rule::Replace:
            if (r.find.isEmpty()) break;
            if (r.regex) {
                if (re.isValid()) base.replace(re, r.replace);
            } else {
                base.replace(r.find, r.replace, r.caseSensitive ? Qt::CaseSensitive : Qt::CaseInsensitive);
            }
            break;
        case Rule::Template: {
            QString t = r.pattern;
            t.replace("{nombre}", base);
            t.replace("{n}", QString("%1").arg(r.start + i, digits, 10, QChar('0')));
            const QDateTime d = dates.value(i);
            t.replace("{fecha}", d.isValid() ? d.toString("yyyy-MM-dd") : QString());
            base = t;
            break;
        }
        case Rule::Add: base = r.prefix + base + r.suffix; break;
        case Rule::Case: base = changeCase(base, r.caseMode); break;
        }
        out << base + ext;
    }
    return out;
}

QString BatchRename::problem(const QString &dir, const QString &newName, const QStringList &allNew, const QStringList &oldNames)
{
    if (newName.trimmed().isEmpty()) return i18n("El nombre queda vacío.");
    if (newName.contains('/')) return i18n("El nombre no puede contener «/».");
    if (newName == "." || newName == "..") return i18n("Ese nombre no se puede usar.");
    if (allNew.count(newName) > 1) return i18n("Dos elementos acabarían con el mismo nombre.");
    // Taken by something outside the batch. (An item of the batch that keeps
    // the name shows up above, as the same new name twice.)
    if (const QFileInfo fi(dir + '/' + newName); (fi.exists() || fi.isSymLink()) && !oldNames.contains(newName)) return i18n("Ya existe «%1».").arg(newName);
    return {};
}

QList<QPair<QString, QString>> BatchRename::run(const QStringList &paths, const QStringList &newNames, QStringList *errors)
{
    struct Step {
        QString from, tmp, to;
    };
    QList<Step> steps;
    for (int i = 0; i < paths.size(); ++i) {
        const QFileInfo fi(paths[i]);
        if (fi.fileName() == newNames.value(i) || newNames.value(i).isEmpty()) continue;
        const QString tmp = fi.absolutePath() + "/.luna-renombrando-" + QString::number(QRandomGenerator::global()->generate(), 16) + '-' + QString::number(i);
        steps.append({paths[i], tmp, fi.absolutePath() + '/' + newNames[i]});
    }
    // 1) out of the way, 2) into place: a swap never meets a taken name
    for (Step &s : steps)
        if (!FileOps::renameNoReplace(s.from, s.tmp)) {
            if (errors) *errors << QFileInfo(s.from).fileName();
            s.tmp.clear();
        }
    QList<QPair<QString, QString>> done;
    for (const Step &s : steps) {
        if (s.tmp.isEmpty()) continue;
        if (FileOps::renameNoReplace(s.tmp, s.to)) {
            done.append({s.from, s.to});
        } else {
            FileOps::renameNoReplace(s.tmp, s.from);   // back where it was
            if (errors) *errors << QFileInfo(s.from).fileName();
        }
    }
    return done;
}

// ------------------------------------------------------------------ dialog
RenameDialog::RenameDialog(const QStringList &paths, QWidget *parent) : QDialog(parent), m_paths(paths)
{
    setWindowTitle(i18n("Renombrar %1 elementos").arg(paths.size()));
    resize(720, 560);
    auto *v = new QVBoxLayout(this);
    auto *top = new QFormLayout;
    m_mode = new QComboBox;
    m_mode->addItems({i18n("Buscar y reemplazar"), i18n("Plantilla y numeración"), i18n("Añadir texto"), i18n("Mayúsculas y minúsculas")});
    top->addRow(i18n("Cambiar:"), m_mode);
    v->addLayout(top);

    m_pages = new QStackedWidget;
    auto page = [this] {
        auto *w = new QWidget;
        auto *f = new QFormLayout(w);
        f->setContentsMargins(0, 0, 0, 0);
        m_pages->addWidget(w);
        return f;
    };
    QFormLayout *f = page();
    m_find = new QLineEdit;
    m_replace = new QLineEdit;
    m_regex = new QCheckBox(i18n("Expresión regular (\\1… en el reemplazo)"));
    m_caseSensitive = new QCheckBox(i18n("Distinguir mayúsculas"));
    f->addRow(i18n("Buscar:"), m_find);
    f->addRow(i18n("Reemplazar por:"), m_replace);
    f->addRow("", m_regex);
    f->addRow("", m_caseSensitive);

    f = page();
    m_pattern = new QLineEdit(i18n("Foto {n}"));
    m_start = new QSpinBox;
    m_start->setRange(0, 999999);
    m_start->setValue(1);
    m_digits = new QSpinBox;
    m_digits->setRange(0, 9);
    m_digits->setSpecialValueText(i18n("Los necesarios"));
    m_order = new QComboBox;
    m_order->addItems({i18n("Nombre"), i18n("Fecha de modificación")});
    auto *help = new QLabel(i18n("{nombre}: el nombre actual · {n}: el número · {fecha}: la fecha de modificación (AAAA-MM-DD)"));
    help->setProperty("role", "dim");
    help->setWordWrap(true);
    f->addRow(i18n("Plantilla:"), m_pattern);
    f->addRow("", help);
    f->addRow(i18n("Empezar en:"), m_start);
    f->addRow(i18n("Cifras:"), m_digits);
    f->addRow(i18n("Numerar por:"), m_order);

    f = page();
    m_prefix = new QLineEdit;
    m_suffix = new QLineEdit;
    f->addRow(i18n("Al principio:"), m_prefix);
    f->addRow(i18n("Al final:"), m_suffix);

    f = page();
    m_case = new QComboBox;
    m_case->addItems({i18n("todo en minúsculas"), i18n("TODO EN MAYÚSCULAS"), i18n("Cada Palabra Con Mayúscula"), i18n("Como una frase")});
    f->addRow(i18n("Poner:"), m_case);
    v->addWidget(m_pages);

    m_keepExt = new QCheckBox(i18n("No tocar la extensión"));
    m_keepExt->setChecked(true);
    v->addWidget(m_keepExt);

    m_preview = new QTreeWidget;
    m_preview->setHeaderLabels({i18n("Nombre actual"), i18n("Nombre nuevo")});
    m_preview->setRootIsDecorated(false);
    m_preview->header()->setSectionResizeMode(QHeaderView::Stretch);
    m_preview->setSelectionMode(QAbstractItemView::NoSelection);
    v->addWidget(m_preview, 1);

    auto *buttons = new QDialogButtonBox(QDialogButtonBox::Cancel);
    m_ok = buttons->addButton(i18n("Renombrar"), QDialogButtonBox::AcceptRole);
    m_ok->setDefault(true);
    v->addWidget(buttons);
    connect(buttons, &QDialogButtonBox::rejected, this, &QDialog::reject);
    connect(m_ok, &QPushButton::clicked, this, [this] {
        const QStringList paths = orderedPaths();
        QStringList names;
        QList<QDateTime> dates;
        for (const QString &p : paths) {
            names << QFileInfo(p).fileName();
            dates << QFileInfo(p).lastModified();
        }
        m_renamed = BatchRename::run(paths, BatchRename::apply(rule(), names, dates), &m_errors);
        accept();
    });

    connect(m_mode, &QComboBox::currentIndexChanged, m_pages, &QStackedWidget::setCurrentIndex);
    for (QLineEdit *e : {m_find, m_replace, m_pattern, m_prefix, m_suffix}) connect(e, &QLineEdit::textChanged, this, &RenameDialog::updatePreview);
    for (QCheckBox *c : {m_regex, m_caseSensitive, m_keepExt}) connect(c, &QCheckBox::toggled, this, &RenameDialog::updatePreview);
    for (QComboBox *c : {m_mode, m_order, m_case}) connect(c, &QComboBox::currentIndexChanged, this, &RenameDialog::updatePreview);
    for (QSpinBox *s : {m_start, m_digits}) connect(s, &QSpinBox::valueChanged, this, &RenameDialog::updatePreview);
    updatePreview();
    m_find->setFocus();
}

BatchRename::Rule RenameDialog::rule() const
{
    BatchRename::Rule r;
    r.mode = BatchRename::Rule::Mode(m_mode->currentIndex());
    r.find = m_find->text();
    r.replace = m_replace->text();
    r.regex = m_regex->isChecked();
    r.caseSensitive = m_caseSensitive->isChecked();
    r.pattern = m_pattern->text();
    r.start = m_start->value();
    r.digits = m_digits->value();
    r.prefix = m_prefix->text();
    r.suffix = m_suffix->text();
    r.caseMode = BatchRename::Rule::CaseMode(m_case->currentIndex());
    r.keepExtension = m_keepExt->isChecked();
    return r;
}

QStringList RenameDialog::orderedPaths() const
{
    QStringList p = m_paths;
    if (m_order->currentIndex() == 1)
        std::stable_sort(p.begin(), p.end(), [](const QString &a, const QString &b) { return QFileInfo(a).lastModified() < QFileInfo(b).lastModified(); });
    else
        std::stable_sort(p.begin(), p.end(), [](const QString &a, const QString &b) {
            return FsModel::collator().compare(QFileInfo(a).fileName(), QFileInfo(b).fileName()) < 0;
        });
    return p;
}

void RenameDialog::updatePreview()
{
    const QStringList paths = orderedPaths();
    QStringList names;
    QList<QDateTime> dates;
    for (const QString &p : paths) {
        names << QFileInfo(p).fileName();
        dates << QFileInfo(p).lastModified();
    }
    const BatchRename::Rule r = rule();
    if (r.mode == BatchRename::Rule::Replace && r.regex && !QRegularExpression(r.find).isValid()) {
        m_find->setToolTip(QRegularExpression(r.find).errorString());
        m_find->setStyleSheet(QString("border-color: %1;").arg(Theme::get().red.name()));
    } else {
        m_find->setToolTip({});
        m_find->setStyleSheet({});
    }
    const QStringList fresh = BatchRename::apply(r, names, dates);
    m_preview->clear();
    int changes = 0, problems = 0;
    QFont bold = m_preview->font();
    bold.setBold(true);
    for (int i = 0; i < paths.size(); ++i) {
        auto *it = new QTreeWidgetItem(m_preview, {names[i], fresh[i]});
        const QString why = BatchRename::problem(QFileInfo(paths[i]).absolutePath(), fresh[i], fresh, names);
        if (!why.isEmpty() && fresh[i] != names[i]) {
            ++problems;
            it->setForeground(1, Theme::get().red);
            it->setToolTip(1, why);
        } else if (fresh[i] != names[i]) {
            ++changes;
            it->setForeground(1, Theme::get().accent);
            it->setFont(1, bold);
        } else {
            it->setForeground(1, Theme::get().fgDim);
        }
    }
    m_ok->setEnabled(changes > 0 && problems == 0);
    m_ok->setToolTip(problems ? i18n("Hay nombres que no se pueden usar (en rojo)") : QString());
}
