import { Line } from '@ant-design/plots';

export interface TrendPoint {
    date: string;
    type: string;
    value: number;
}

interface TrendChartProps {
    data: TrendPoint[];
    isDarkMode: boolean;
}

const TrendChart = ({ data, isDarkMode }: TrendChartProps) => {
    const config = {
        data,
        xField: 'date',
        yField: 'value',
        colorField: 'type',
        theme: isDarkMode ? { type: 'classicDark' } : { type: 'classic' },
        height: 360,
        smooth: true,
        // 30 个日期横着排会糊成一片，只留「月-日」
        axis: { x: { labelFormatter: (v: string) => String(v).slice(5) } },
    };
    return <Line {...config} />;
};

export default TrendChart;
