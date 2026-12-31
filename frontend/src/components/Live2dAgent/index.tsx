import { lazy, Suspense, useEffect } from 'react';
import { useReaderLayout } from './useReaderLayout';
import '../../frontHome/Content/ReadArticle/zoomOverlay';
import { loadAgent } from './loader';
import { installWeatherContext, warmWeather } from './weather';

const SupportMode = lazy(() => import('./SupportMode'));
const FishingGame = lazy(() => import('./FishingGame'));
const GuidedTour = lazy(() => import('./GuidedTour'));

const Live2dAgent: React.FC = () => {
  useReaderLayout();
  useEffect(() => {
    const cleanup = installWeatherContext();
    // Load the 220KB markdown sanitizer chunk asynchronously in parallel with widget scripts
    // so it never blocks initial public homepage/article JS parse.
    void Promise.all([
      import('../../utils/chatMarkdown'),
      loadAgent(),
    ])
      .then(() => warmWeather())
      .catch(error => console.error('[Live2dAgent]', error));
    return cleanup;
  }, []);
  return (
    <Suspense fallback={null}>
      <SupportMode />
      <FishingGame />
      <GuidedTour />
    </Suspense>
  );
};
Live2dAgent.displayName = 'Live2dAgent';
export default Live2dAgent;
