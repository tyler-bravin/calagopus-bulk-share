import { faShareNodes } from '@fortawesome/free-solid-svg-icons';
import { Extension, ExtensionContext } from 'shared';
import BulkSharePage from './BulkSharePage.tsx';

class DevTylerbravinBulkshareExtension extends Extension {
  public cardConfigurationPage: React.FC | null = null;
  public cardComponent: React.FC | null = null;

  public initialize(ctx: ExtensionContext): void {
    ctx.extensionRegistry.enterRoutes((routes) =>
      routes.addAccountRoute({
        name: () => 'Bulk Share',
        icon: faShareNodes,
        path: '/bulk-share',
        element: BulkSharePage,
      }),
    );
  }
}

export default new DevTylerbravinBulkshareExtension();
