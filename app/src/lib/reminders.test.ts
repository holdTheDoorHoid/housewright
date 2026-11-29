import { describe, expect, it } from 'vitest';
import { phonePlatform } from './reminders';

describe('phonePlatform', () => {
  it('tells Android, iPhone and iPad apart from a desktop', () => {
    expect(phonePlatform('Mozilla/5.0 (Linux; Android 15; Pixel 9) AppleWebKit/537.36 Chrome/131 Mobile', 5)).toBe('android');
    expect(phonePlatform('Mozilla/5.0 (iPhone; CPU iPhone OS 18_2 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Mobile/15E148', 5)).toBe('ios');
    // An iPad asks for desktop pages: it looks like a Mac with touch.
    expect(phonePlatform('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)', 5)).toBe('ios');
    expect(phonePlatform('Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)', 0)).toBeNull();
    expect(phonePlatform('Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 (KHTML, like Gecko)', 0)).toBeNull();
  });
});
