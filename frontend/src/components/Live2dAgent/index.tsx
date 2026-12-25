import {useEffect} from 'react';
import {useReaderLayout} from './useReaderLayout';
import '../../utils/chatMarkdown';
import '../../frontHome/Content/ReadArticle/zoomOverlay';
import {loadAgent} from './loader';
import {installWeatherContext, warmWeather} from './weather';
import SupportMode from './SupportMode';
import FishingGame from './FishingGame';
import GuidedTour from './GuidedTour';

const Live2dAgent: React.FC = () => {
  useReaderLayout();
  useEffect(() => {
    const cleanup = installWeatherContext();
    void loadAgent().then(() => warmWeather()).catch(error => console.error('[Live2dAgent]', error));
    return cleanup;
  }, []);
  return (
    <>
      <SupportMode/>
      <FishingGame/>
      <GuidedTour/>
    </>
  );
};
Live2dAgent.displayName = 'Live2dAgent';
export default Live2dAgent;
