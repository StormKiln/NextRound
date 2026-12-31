import { Cloud, Download, Info, Settings2, X } from 'lucide-react';
import { useState } from 'react';
import { Dialog } from '@/components/dialog';
import { ExternalLink } from '@/components/external-link';
import { Button } from '@/components/ui/button';
import { BackupPanel } from '@/features/backup/panel';
import { SyncSettings } from '@/features/sync/settings';
import { useSyncing } from '@/features/sync/sync';
import { deviceName, ios } from '@/native/platform';
import icon from '../../../../../assets/icons/ios/AppIcon.appiconset/AppIcon.png';
import { version } from '../../../package.json';
import { EquipmentSettings } from './equipment-settings';
import { GeneralSettings } from './general';
import { IosSettings } from './ios-settings';
import { UpdatePanel } from './update-panel';
import { useUpdates } from './updates';

export function Settings({
  onClose,
  initialSection = 'general',
}: {
  onClose: () => void;
  initialSection?: 'general' | 'updates' | 'equipment';
}) {
  const installing = useUpdates((s) => ['downloading', 'installing'].includes(s.status));
  const dismiss = () => {
    if (!installing) onClose();
  };
  const [section, setSection] = useState<
    'general' | 'updates' | 'about' | 'equipment' | 'backup' | 'sync'
  >(initialSection);
  const syncing = useSyncing();
  return (
    <Dialog title="Settings" onClose={dismiss} className="settings-dialog">
      <div className="settings-layout">
        <nav className="settings-sidebar" aria-label="Settings categories">
          <Button
            variant="ghost"
            aria-pressed={section === 'general'}
            onClick={() => setSection('general')}
          >
            <Settings2 size={17} />
            General
          </Button>
          {!ios && (
            <Button
              variant="ghost"
              aria-pressed={section === 'updates'}
              onClick={() => setSection('updates')}
            >
              <Download size={17} />
              Updates
            </Button>
          )}
          <Button
            variant="ghost"
            aria-pressed={section === 'about'}
            onClick={() => setSection('about')}
          >
            <Info size={17} />
            About
          </Button>
          <Button
            variant="ghost"
            aria-pressed={section === 'equipment'}
            onClick={() => setSection('equipment')}
          >
            <Settings2 size={17} /> Equipment
          </Button>
          <Button
            variant="ghost"
            aria-pressed={section === 'sync'}
            onClick={() => setSection('sync')}
          >
            <Cloud size={17} />
            iCloud
          </Button>
          <Button
            variant="ghost"
            aria-pressed={section === 'backup'}
            onClick={() => setSection('backup')}
          >
            <Download size={17} />
            Backup
          </Button>
        </nav>
        <section className="settings-content">
          <Button
            className="settings-close"
            variant="ghost"
            size="icon"
            aria-label="Close Settings"
            onClick={dismiss}
            disabled={installing}
          >
            <X size={18} />
          </Button>
          {section === 'backup' ? (
            <BackupPanel />
          ) : section === 'sync' ? (
            <SyncSettings />
          ) : section === 'general' ? (
            ios ? (
              <IosSettings />
            ) : (
              <GeneralSettings />
            )
          ) : section === 'equipment' ? (
            <EquipmentSettings />
          ) : section === 'about' ? (
            <>
              <img className="about-icon" src={icon} alt="" />
              <h3>NextRound</h3>
              <p>Version {version}</p>
              <p>A little structure. A stronger session.</p>
              <div className="settings-group">
                <ExternalLink page="privacy">Privacy policy</ExternalLink>
                <ExternalLink page="releases">Release notes</ExternalLink>
                <ExternalLink page="issues">Feedback &amp; support</ExternalLink>
              </div>
              <p className="muted">
                Made for {ios ? 'iPhone and iPad' : 'macOS'}. Saved workouts and history{' '}
                {syncing ? 'sync through your own iCloud account.' : `stay on this ${deviceName}.`}
              </p>
            </>
          ) : (
            <UpdatePanel />
          )}
        </section>
      </div>
    </Dialog>
  );
}
