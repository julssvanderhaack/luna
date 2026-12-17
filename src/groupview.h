// The icon view. As a plain QListView it lays items out on a grid; with
// grouping on (Settings::groupBy) it lays them out itself instead: a heading
// for each group (FsModel::GroupRole, "Hoy", "Imágenes"…) and the group's
// items on rows of the same grid below it. The model must keep each group's
// items together (SortProxy::setGrouping).
#pragma once
#include <QListView>
#include <vector>

class GroupedIconView : public QListView {
    Q_OBJECT
public:
    using QListView::QListView;
    void setGrouped(bool on);
    bool grouped() const { return m_grouped; }

    QRect visualRect(const QModelIndex &index) const override;
    QModelIndex indexAt(const QPoint &p) const override;
    void scrollTo(const QModelIndex &index, ScrollHint hint = EnsureVisible) override;
    void doItemsLayout() override;
    // headings, in contents coordinates (for tests)
    struct Heading {
        QRect rect;
        QString label;
        int count = 0;
    };
    const std::vector<Heading> &headings() const { return m_headings; }

protected:
    QModelIndex moveCursor(CursorAction action, Qt::KeyboardModifiers modifiers) override;
    int horizontalOffset() const override;
    int verticalOffset() const override;
    void setSelection(const QRect &rect, QItemSelectionModel::SelectionFlags flags) override;
    QRegion visualRegionForSelection(const QItemSelection &selection) const override;
    void updateGeometries() override;
    void paintEvent(QPaintEvent *e) override;
    void resizeEvent(QResizeEvent *e) override;
    void mousePressEvent(QMouseEvent *e) override;
    void mouseMoveEvent(QMouseEvent *e) override;
    void mouseReleaseEvent(QMouseEvent *e) override;

private:
    void relayout();
    int headingHeight() const;
    QRect contentsRect(int row) const;   // the item's rectangle, in contents coordinates
    bool m_grouped = false;
    std::vector<QRect> m_rects;          // per row of the root, contents coordinates
    std::vector<Heading> m_headings;
    int m_height = 0;                    // of all the contents
    QPoint m_press{-1, -1};              // rubber band start (contents), when it began on empty space
    QRect m_band;                        // rubber band, viewport coordinates
};
