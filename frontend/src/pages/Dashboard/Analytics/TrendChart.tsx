import { useMemo } from 'react';
import { Line, type LineConfig } from '@ant-design/plots';

export interface TrendPoint {
    date: string;
    type: string;
    value: number;
}

interface TrendChartProps {
    data: TrendPoint[];
    isDarkMode: boolean;
}

const CHART_FONT_FAMILY =
    '-apple-system, BlinkMacSystemFont, "PingFang SC", "Hiragino Sans GB", "Microsoft YaHei", "Segoe UI", sans-serif';

const LIGHT_PALETTE = ['#4f63d2', '#d95389', '#d48a28', '#1f9d8b'];
const DARK_PALETTE = ['#7c93ff', '#f47bb0', '#f0b85c', '#45d1bd'];

const TrendChart = ({ data, isDarkMode }: TrendChartProps) => {
    const config = useMemo<LineConfig>(() => {
        const inkMuted = isDarkMode ? '#94a3b8' : '#6b5f73';
        const inkStrong = isDarkMode ? '#e2e8f0' : '#35293b';
        const gridStroke = isDarkMode ? 'rgba(148, 163, 184, 0.16)' : 'rgba(120, 102, 132, 0.14)';
        const axisStroke = isDarkMode ? 'rgba(148, 163, 184, 0.24)' : 'rgba(120, 102, 132, 0.22)';
        const maxVal = data.reduce((m, item) => Math.max(m, item.value), 0);

        return {
            data,
            xField: 'date',
            yField: 'value',
            colorField: 'type',
            autoFit: true,
            height: 340,
            paddingTop: 18,
            paddingBottom: 38,
            paddingLeft: 44,
            paddingRight: 20,
            shapeField: 'smooth',
            theme: isDarkMode ? { type: 'classicDark' } : { type: 'classic' },
            scale: {
                color: { range: isDarkMode ? DARK_PALETTE : LIGHT_PALETTE },
                y: {
                    nice: true,
                    domainMin: 0,
                    ...(maxVal < 5 ? { tickCount: Math.max(2, maxVal + 1) } : {}),
                },
            },
            style: {
                lineWidth: 2.4,
                lineCap: 'round',
                lineJoin: 'round',
            },
            point: {
                shapeField: 'circle',
                sizeField: 2.5,
                style: {
                    fillOpacity: 0.9,
                    stroke: isDarkMode ? '#141c2b' : '#ffffff',
                    lineWidth: 1.5,
                },
            },
            legend: {
                color: {
                    position: 'top',
                    layout: { justifyContent: 'flex-start' },
                    itemMarker: 'circle',
                    itemMarkerSize: 8,
                    itemSpacing: 18,
                    itemLabelFontFamily: CHART_FONT_FAMILY,
                    itemLabelFontSize: 12.5,
                    itemLabelFontWeight: 500,
                    itemLabelFill: inkStrong,
                },
            },
            axis: {
                x: {
                    title: false,
                    line: true,
                    lineStroke: axisStroke,
                    tick: false,
                    labelAutoHide: true,
                    labelAutoRotate: false,
                    labelSpacing: 10,
                    labelFontFamily: CHART_FONT_FAMILY,
                    labelFontSize: 12,
                    labelFill: inkMuted,
                    labelFormatter: (v: string) => String(v).slice(5),
                },
                y: {
                    title: false,
                    line: false,
                    tick: false,
                    grid: true,
                    gridStroke,
                    gridLineDash: [4, 4],
                    labelSpacing: 10,
                    labelFontFamily: CHART_FONT_FAMILY,
                    labelFontSize: 12,
                    labelFill: inkMuted,
                    labelFormatter: (v: number) =>
                        Number.isInteger(Number(v)) ? Number(v).toLocaleString('en-US') : '',
                },
            },
            tooltip: {
                title: (d: TrendPoint) => d.date,
                items: [
                    {
                        channel: 'y',
                        valueFormatter: (v: number) => Number(v ?? 0).toLocaleString('en-US'),
                    },
                ],
            },
            interaction: {
                tooltip: {
                    marker: true,
                    crosshairs: true,
                    crosshairsStroke: isDarkMode ? 'rgba(148, 163, 184, 0.35)' : 'rgba(120, 102, 132, 0.3)',
                    crosshairsLineDash: [4, 4],
                },
            },
        };
    }, [data, isDarkMode]);

    return (
        <div className="akChartInner">
            <Line {...config} />
        </div>
    );
};

export default TrendChart;
