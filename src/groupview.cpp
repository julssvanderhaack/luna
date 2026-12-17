#include "groupview.h"
#include "fsmodel.h"
#include "theme.h"
#include <QMouseEvent>
#include <QPainter>
#include <QScrollBar>

void GroupedIconView::setGrouped(bool on)
{
    if (on == m_grouped) return;
    m_grouped = on;
    m_rects.clear();
    m_headings.clear();
    scheduleDelayedItemsLayout();
    viewport()->update();
}

int GroupedIconView::headingHeight() const { return fontMetrics().height() * 2 + 8; }

void GroupedIconView::doItemsLayout()
{
    QListView::doItemsLayout();   // its own layout too: it is what shows when grouping is off
    if (m_grouped) {
        relayout();
        updateGeometries();
        viewport()->update();
    }
}

void GroupedIconView::relayout()
{
    m_rects.clear();
    m_headings.clear();
    m_height = 0;
    QAbstractItemModel *m = model();
    if (!m) return;
    const QSize grid = gridSize().isValid() ? gridSize() : QSize(128, 128);
    const int width = viewport()->width();
    const int cols = std::max(1, (width - 2 * spacing()) / grid.width());
    const int left = std::max(spacing(), (width - cols * grid.width()) / 2);   // the grid centred, as QListView's Adjust leaves it
    QStyleOptionViewItem opt;
    initViewItemOption(&opt);
    const int rows = m->rowCount(rootIndex());
    m_rects.resize(rows);
    int y = spacing(), col = 0;
    QString current;
    bool first = true;
    for (int r = 0; r < rows; ++r) {
        const QModelIndex ix = m->index(r, modelColumn(), rootIndex());
        const QString label = ix.data(FsModel::GroupRole).toString();
        if (first || label != current) {
            if (!first && col > 0) y += grid.height();   // close the unfinished row
            col = 0;
            m_headings.push_back({QRect(left, y, cols * grid.width(), headingHeight()), label, 0});
            y += headingHeight();
            current = label;
            first = false;
        }
        ++m_headings.back().count;
        const QSize sh = itemDelegateForIndex(ix)->sizeHint(opt, ix).boundedTo(grid);
        const int x = left + col * grid.width();
        m_rects[r] = QRect(x + (grid.width() - sh.width()) / 2, y, sh.width(), sh.height());
        if (++col == cols) {
            col = 0;
            y += grid.height();
        }
    }
    if (col > 0) y += grid.height();
    m_height = y + spacing();
}

QRect GroupedIconView::contentsRect(int row) const
{
    return row >= 0 && row < int(m_rects.size()) ? m_rects[row] : QRect();
}

QRect GroupedIconView::visualRect(const QModelIndex &index) const
{
    if (!m_grouped) return QListView::visualRect(index);
    if (!index.isValid() || index.parent() != rootIndex() || index.column() != modelColumn()) return {};
    const QRect r = contentsRect(index.row());
    return r.isNull() ? r : r.translated(-horizontalOffset(), -verticalOffset());
}

QModelIndex GroupedIconView::indexAt(const QPoint &p) const
{
    if (!m_grouped) return QListView::indexAt(p);
    const QPoint c = p + QPoint(horizontalOffset(), verticalOffset());
    // items go down the screen in rows a grid cell high: skip the rows above the point
    const int gh = gridSize().isValid() ? gridSize().height() : 128;
    auto it = std::lower_bound(m_rects.begin(), m_rects.end(), c.y(), [gh](const QRect &r, int y) { return r.top() + gh <= y; });
    for (; it != m_rects.end() && it->top() <= c.y(); ++it)
        if (it->contains(c)) return model()->index(int(it - m_rects.begin()), modelColumn(), rootIndex());
    return {};
}

void GroupedIconView::scrollTo(const QModelIndex &index, ScrollHint hint)
{
    if (!m_grouped) return QListView::scrollTo(index, hint);
    const QRect r = contentsRect(index.row());
    if (r.isNull()) return;
    const int top = verticalOffset(), h = viewport()->height();
    int to = top;
    // a group's first row shows its heading too
    int want = r.top();
    for (const Heading &g : m_headings)
        if (g.rect.bottom() + 1 == r.top()) want = g.rect.top();
    switch (hint) {
    case PositionAtTop: to = want; break;
    case PositionAtBottom: to = r.bottom() - h + spacing(); break;
    case PositionAtCenter: to = r.center().y() - h / 2; break;
    default:
        if (want < top) to = want;
        else if (r.bottom() > top + h) to = r.bottom() - h + spacing();
        break;
    }
    verticalScrollBar()->setValue(to);
}

int GroupedIconView::horizontalOffset() const { return m_grouped ? 0 : QListView::horizontalOffset(); }
int GroupedIconView::verticalOffset() const { return m_grouped ? verticalScrollBar()->value() : QListView::verticalOffset(); }

QModelIndex GroupedIconView::moveCursor(CursorAction action, Qt::KeyboardModifiers modifiers)
{
    if (!m_grouped) return QListView::moveCursor(action, modifiers);
    const int n = int(m_rects.size());
    if (n == 0) return {};
    const QModelIndex cur = currentIndex();
    int row = cur.isValid() ? cur.row() : -1;
    if (row < 0) return model()->index(0, modelColumn(), rootIndex());
    const QRect here = m_rects[row];
    // the item on the next row up or down (across a heading too) nearest to this one's column
    auto vertical = [&](int dir) {
        int best = row, bestDx = INT_MAX, lineY = INT_MIN;
        for (int r = row + dir; r >= 0 && r < n; r += dir) {
            const QRect &o = m_rects[r];
            if (o.top() == here.top()) continue;   // same row
            if (lineY == INT_MIN) lineY = o.top();
            if (o.top() != lineY) break;
            const int dx = std::abs(o.center().x() - here.center().x());
            if (dx < bestDx) {
                bestDx = dx;
                best = r;
            }
        }
        return best;
    };
    switch (action) {
    case MoveLeft:
    case MovePrevious: row = std::max(0, row - 1); break;
    case MoveRight:
    case MoveNext: row = std::min(n - 1, row + 1); break;
    case MoveUp: row = vertical(-1); break;
    case MoveDown: row = vertical(1); break;
    case MoveHome: row = 0; break;
    case MoveEnd: row = n - 1; break;
    case MovePageUp:
    case MovePageDown: {
        const int dir = action == MovePageUp ? -1 : 1;
        const int target = here.center().y() + dir * viewport()->height();
        int best = row;
        for (int r = row; r >= 0 && r < n; r += dir) {
            if ((m_rects[r].center().y() - target) * dir > 0) break;
            best = r;
        }
        row = best;
        break;
    }
    }
    return model()->index(row, modelColumn(), rootIndex());
}

void GroupedIconView::setSelection(const QRect &rect, QItemSelectionModel::SelectionFlags flags)
{
    if (!m_grouped) return QListView::setSelection(rect, flags);
    const QRect c = rect.normalized().translated(horizontalOffset(), verticalOffset());
    QItemSelection sel;
    int start = -1;
    auto close = [&](int end) {
        if (start >= 0)
            sel.select(model()->index(start, modelColumn(), rootIndex()), model()->index(end, modelColumn(), rootIndex()));
        start = -1;
    };
    for (int r = 0; r < int(m_rects.size()); ++r) {
        if (m_rects[r].intersects(c)) {
            if (start < 0) start = r;
        } else {
            close(r - 1);
        }
    }
    close(int(m_rects.size()) - 1);
    selectionModel()->select(sel, flags);
}

QRegion GroupedIconView::visualRegionForSelection(const QItemSelection &selection) const
{
    if (!m_grouped) return QListView::visualRegionForSelection(selection);
    QRegion region;
    for (const QItemSelectionRange &range : selection)
        for (int r = range.top(); r <= range.bottom(); ++r) region += visualRect(model()->index(r, modelColumn(), rootIndex()));
    return region;
}

void GroupedIconView::updateGeometries()
{
    if (!m_grouped) return QListView::updateGeometries();
    QAbstractItemView::updateGeometries();
    horizontalScrollBar()->setRange(0, 0);
    const QSize grid = gridSize().isValid() ? gridSize() : QSize(128, 128);
    verticalScrollBar()->setSingleStep(std::max(1, grid.height() / 4));
    verticalScrollBar()->setPageStep(viewport()->height());
    verticalScrollBar()->setRange(0, std::max(0, m_height - viewport()->height()));
}

void GroupedIconView::resizeEvent(QResizeEvent *e)
{
    QListView::resizeEvent(e);
    if (m_grouped) doItemsLayout();
}

void GroupedIconView::paintEvent(QPaintEvent *e)
{
    if (!m_grouped) return QListView::paintEvent(e);
    QPainter p(viewport());
    const Theme &th = Theme::get();
    const int dy = verticalOffset();
    const QRect area = e->rect().translated(0, dy);   // contents coordinates
    // headings: the group's name, how many, and a line under them
    QFont bold = font();
    bold.setBold(true);
    for (const Heading &g : m_headings) {
        if (!g.rect.intersects(area)) continue;
        const QRect r = g.rect.translated(0, -dy).adjusted(6, 0, -6, -4);
        p.setFont(bold);
        p.setPen(th.fg);
        const QFontMetrics bm(bold);
        const QRect text(r.left(), r.bottom() - bm.height() - 4, r.width(), bm.height());
        p.drawText(text, Qt::AlignLeft | Qt::AlignVCenter, g.label);
        p.setFont(font());
        p.setPen(th.fgDim);
        p.drawText(text.adjusted(bm.horizontalAdvance(g.label) + 10, 0, 0, 0), Qt::AlignLeft | Qt::AlignVCenter, QString::number(g.count));
        p.fillRect(QRect(r.left(), r.bottom(), r.width(), 1), th.muted);
    }
    // items
    QStyleOptionViewItem opt;
    initViewItemOption(&opt);
    const QModelIndex hover = indexAt(viewport()->mapFromGlobal(QCursor::pos()));
    const QModelIndex cur = currentIndex();
    const bool focus = hasFocus();
    for (int r = 0; r < int(m_rects.size()); ++r) {
        const QRect &c = m_rects[r];
        if (c.top() > area.bottom()) break;
        if (!c.intersects(area)) continue;
        const QModelIndex ix = model()->index(r, modelColumn(), rootIndex());
        QStyleOptionViewItem o = opt;
        o.rect = c.translated(0, -dy);
        o.state &= ~(QStyle::State_Selected | QStyle::State_MouseOver | QStyle::State_HasFocus);
        if (selectionModel() && selectionModel()->isSelected(ix)) o.state |= QStyle::State_Selected;
        if (ix == hover && underMouse()) o.state |= QStyle::State_MouseOver;
        if (ix == cur && focus) o.state |= QStyle::State_HasFocus;
        itemDelegateForIndex(ix)->paint(&p, o, ix);
    }
    if (m_band.isValid()) {
        QColor fill = th.accent;
        fill.setAlpha(40);
        p.setPen(th.accent);
        p.setBrush(fill);
        p.drawRect(m_band.adjusted(0, 0, -1, -1));
    }
}

void GroupedIconView::mousePressEvent(QMouseEvent *e)
{
    QListView::mousePressEvent(e);
    m_press = m_grouped && e->button() == Qt::LeftButton && !indexAt(e->position().toPoint()).isValid()
                  ? e->position().toPoint() + QPoint(0, verticalOffset())
                  : QPoint(-1, -1);
}

void GroupedIconView::mouseMoveEvent(QMouseEvent *e)
{
    QListView::mouseMoveEvent(e);
    if (!m_grouped || m_press.x() < 0 || !(e->buttons() & Qt::LeftButton)) return;
    const QRect old = m_band;
    m_band = QRect(m_press - QPoint(0, verticalOffset()), e->position().toPoint()).normalized();
    viewport()->update(old.united(m_band).adjusted(-2, -2, 2, 2));
}

void GroupedIconView::mouseReleaseEvent(QMouseEvent *e)
{
    QListView::mouseReleaseEvent(e);
    if (m_band.isValid()) viewport()->update(m_band.adjusted(-2, -2, 2, 2));
    m_band = QRect();
    m_press = QPoint(-1, -1);
}
