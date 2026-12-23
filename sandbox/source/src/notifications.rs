/// Email a reminder before each booking starts.
pub fn send_reminders(config: &Config) -> Result<()> {
    for booking in Booking::starting_within(config.notifications.reminder_minutes)? {
        Mailer::send(&config.notifications.sender, booking.owner_email(), "reminder")?;
    }
    Ok(())
}
