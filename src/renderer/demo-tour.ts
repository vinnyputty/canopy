export function showDemoTour(
  demoMode: boolean,
  connections: readonly { id: string }[],
): boolean {
  return demoMode && connections.some((connection) => connection.id === 'demo');
}
